//! Die Befehlszeile: der Dienst selbst und alles, womit ein Mensch ihn
//! einrichtet. Die Befehle arbeiten auf demselben Verzeichnis wie der laufende
//! Dienst; was sie ändern, sieht er in seiner nächsten Runde.

use std::ffi::OsStr;
use std::io::IsTerminal;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use mail_beweis::Schreiber;
use mail_core::eingang::Eingangsstelle;
use mail_core::uebergabestand::Uebergabestand;
use mail_core::{
    Einschaltung, Kern, Kontoaenderung, Kontoentwurf, Markenstand, Signaturart, UEBERNAHME_WARTET,
};
use mail_parser::DateTime;

use crate::ablage::{Ablage, Kanalkonto, Uebernahme, jetzt_ms};
use crate::dienst::{Dienst, NANOHIVE, RUNDE_FRIST, riegel_nehmen};
use crate::kontodatei;
use crate::nanohive::Nanohive;
use crate::postfach::{Kernpostfach, ohne_geheimnis};

const HILFE: &str = "\
rustymail-kanal reicht neue Mails an nanohive weiter und legt freigegebene
Antworten als Entwurf ab. Er sendet nie.

  rustymail-kanal dienst                        läuft, bis er beendet wird
  rustymail-kanal status                        Konten, Zustand, beiseitegelegte Mails
  rustymail-kanal konto einrichten <datei>      Datei mit Rechten 600, schluessel=wert
  rustymail-kanal konto passwort <datei>        nur adresse= und passwort=
  rustymail-kanal konto signatur <adresse> <datei>   Text, oder HTML bei .html
  rustymail-kanal konto an <adresse>            ab jetzt neue Mails weiterreichen
      --empfangsserver <name>   wie sich der eigene Mailserver in „Received“ nennt;
                                ohne ihn gilt kein Absender als bewiesen
      --schreiber stalwart      welches Programm dieser Mailserver ist; nur
                                zusammen mit --empfangsserver
      --uebernehmen             auch wenn ein anderes Gerät dieses Konto abholt;
                                beginnt nach 3 Minuten und holt nach, was es
                                noch nicht weitergab
      --ohne-marke              auch wenn der Mailserver nicht festhalten kann,
                                welches Gerät abholt; dann darf nur dieses
                                eingeschaltet sein
      --vorhandene              auch, was schon im Eingang liegt
  rustymail-kanal konto aus <adresse>
  rustymail-kanal konto entfernen <adresse>

Überall:
  --daten <verzeichnis>   sonst $STATE_DIRECTORY oder /var/lib/rustymail-kanal
  --socket <pfad>         sonst /run/nanohive-channels/mail.sock
  --geraet <name>         sonst der Rechnername; steht in der Marke
  --takt <sekunden>       sonst 60; so oft fragt der Dienst nach neuen Mails
";

/// Was beim Einschalten dastehen muss.
const HINWEIS: &str = "\
Ab jetzt gehen von jeder neuen Mail im Eingang Absender, Betreff, Text und die
Namen der Anhänge an nanohive auf diesem Rechner. Weckt sie dort einen Agenten,
geht ihr Inhalt an das Claude-Modell bei Anthropic.";

/// Warum ein Konto ohne Marke nicht einfach angeht.
const OHNE_MARKE: &str = "\
Dieser Mailserver kann nicht festhalten, welches Gerät abholt (kein IMAP
METADATA, oder ein JMAP-Konto). Holt ein zweites Gerät dasselbe Konto ab, merkt
es niemand, und zwei Agenten bearbeiten dieselbe Mail. Nur wenn sicher kein
anderes Gerät eingeschaltet ist: noch einmal mit --ohne-marke.";

const ANGEFANGEN: &str = "\
nicht eingeschaltet. Das andere Gerät hört trotzdem auf, denn die Marke ist
vielleicht schon ersetzt. Bitte noch einmal mit --uebernehmen aufrufen; dann
wird auch nachgeholt, was es offen ließ.";

#[derive(Debug, PartialEq, Eq)]
struct Aufruf {
    daten: PathBuf,
    socket: PathBuf,
    geraet: Option<String>,
    takt: Duration,
    /// Empfangsserver und Schreiber. Den Schreiber gibt es.
    zeuge: Option<(String, String)>,
    uebernehmen: bool,
    ohne_marke: bool,
    vorhandene: bool,
    /// Was keine Option ist.
    worte: Vec<String>,
}

pub fn ausfuehren(argumente: Vec<String>) -> ExitCode {
    if argumente.is_empty() || argumente.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HILFE}");
        return ExitCode::SUCCESS;
    }
    let als_dienst = argumente.iter().any(|argument| argument == "dienst");
    protokoll_einrichten(if als_dienst { "info" } else { "warn" });
    let ergebnis =
        zerlegen(argumente, std::env::var_os("STATE_DIRECTORY").as_deref()).and_then(|aufruf| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|fehler| fehler.to_string())?
                .block_on(verteilen(&aufruf))
        });
    match ergebnis {
        Ok(meldung) => {
            println!("{meldung}");
            ExitCode::SUCCESS
        }
        Err(grund) => {
            eprintln!("Fehler: {grund}");
            ExitCode::FAILURE
        }
    }
}

/// Nach stderr, also ins Journal. Mit dem festen Filter des Kerns: Auf `trace`
/// stünde sonst die Anmeldung mit dem Passwort darin.
fn protokoll_einrichten(sonst: &str) {
    use tracing_subscriber::prelude::*;
    use tracing_subscriber::{EnvFilter, filter, fmt, registry};

    let stufe = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(sonst));
    registry()
        .with(stufe)
        .with(filter::filter_fn(|meldung| {
            mail_core::protokoll_erlaubt(meldung.target(), *meldung.level())
        }))
        .with(
            fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(std::io::stderr().is_terminal()),
        )
        .init();
}

fn zerlegen(argumente: Vec<String>, zustand: Option<&OsStr>) -> Result<Aufruf, String> {
    let mut aufruf = Aufruf {
        daten: zustand.map_or_else(|| "/var/lib/rustymail-kanal".into(), PathBuf::from),
        socket: "/run/nanohive-channels/mail.sock".into(),
        geraet: None,
        takt: Duration::from_secs(60),
        zeuge: None,
        uebernehmen: false,
        ohne_marke: false,
        vorhandene: false,
        worte: Vec::new(),
    };
    let (mut empfangsserver, mut schreiber) = (None, None);
    let mut rest = argumente.into_iter();
    while let Some(argument) = rest.next() {
        let mut wert = || {
            rest.next()
                .ok_or_else(|| format!("{argument} braucht einen Wert."))
        };
        match argument.as_str() {
            "--daten" => aufruf.daten = wert()?.into(),
            "--socket" => aufruf.socket = wert()?.into(),
            "--geraet" => aufruf.geraet = Some(wert()?),
            "--empfangsserver" => empfangsserver = Some(wert()?),
            "--schreiber" => schreiber = Some(wert()?),
            "--takt" => {
                let sekunden = wert()?.parse().ok().filter(|sekunden| *sekunden > 0);
                aufruf.takt = Duration::from_secs(
                    sekunden.ok_or("--takt braucht eine Zahl von Sekunden, mindestens 1.")?,
                );
            }
            "--uebernehmen" => aufruf.uebernehmen = true,
            "--ohne-marke" => aufruf.ohne_marke = true,
            "--vorhandene" => aufruf.vorhandene = true,
            option if option.starts_with("--") => {
                return Err(format!(
                    "{option} gibt es nicht. Hilfe: rustymail-kanal --help"
                ));
            }
            _ => aufruf.worte.push(argument),
        }
    }
    aufruf.zeuge = zeuge(empfangsserver, schreiber)?;
    Ok(aufruf)
}

/// Beide oder keiner: Ein Server ohne Schreiber bewiese nichts, und das soll
/// niemand erst später merken.
fn zeuge(
    empfangsserver: Option<String>,
    schreiber: Option<String>,
) -> Result<Option<(String, String)>, String> {
    if schreiber
        .as_deref()
        .is_some_and(|name| Schreiber::aus_name(name).is_none())
    {
        return Err("Diesen --schreiber gibt es nicht. Es gibt: stalwart. Nichts geändert.".into());
    }
    match (empfangsserver, schreiber) {
        (None, None) => Ok(None),
        (Some(server), Some(schreiber)) => Ok(Some((server, schreiber))),
        (Some(_), None) => Err(
            "--empfangsserver braucht auch --schreiber, sonst gilt kein Absender als bewiesen. \
             Es gibt: stalwart. Nichts geändert."
                .into(),
        ),
        (None, Some(_)) => {
            Err("--schreiber braucht auch --empfangsserver. Nichts geändert.".into())
        }
    }
}

async fn verteilen(aufruf: &Aufruf) -> Result<String, String> {
    let worte: Vec<&str> = aufruf.worte.iter().map(String::as_str).collect();
    let datei = |pfad: &str| kontodatei::geschuetzt_lesen(Path::new(pfad));
    match worte.as_slice() {
        ["dienst"] => dienst(aufruf).await,
        ["status"] => Umgebung::oeffnen(aufruf)?.status().await,
        ["konto", "einrichten", pfad] => {
            // Erst die Datei: Taugt sie nicht, wird nichts angelegt.
            let entwurf = kontodatei::konto(&datei(pfad)?)?;
            Umgebung::oeffnen(aufruf)?.einrichten(entwurf).await
        }
        ["konto", "passwort", pfad] => {
            let (adresse, passwort) = kontodatei::passwort(&datei(pfad)?)?;
            Umgebung::oeffnen(aufruf)?
                .passwort(&adresse, passwort)
                .await
        }
        ["konto", "signatur", adresse, pfad] => {
            let inhalt = std::fs::read_to_string(pfad)
                .map_err(|fehler| format!("{pfad} ist nicht lesbar: {fehler}"))?;
            let html = Path::new(pfad)
                .extension()
                .is_some_and(|endung| endung == "html" || endung == "htm");
            Umgebung::oeffnen(aufruf)?
                .signatur(adresse, inhalt, html)
                .await
        }
        ["konto", "an", adresse] => Umgebung::oeffnen(aufruf)?.an(adresse, aufruf).await,
        ["konto", "aus", adresse] => Umgebung::oeffnen(aufruf)?.aus(adresse).await,
        ["konto", "entfernen", adresse] => Umgebung::oeffnen(aufruf)?.entfernen(adresse).await,
        _ => Err("Diesen Befehl gibt es nicht. Hilfe: rustymail-kanal --help".into()),
    }
}

async fn dienst(aufruf: &Aufruf) -> Result<String, String> {
    besitzer_pruefen(&aufruf.daten)?;
    let postfach = Kernpostfach::oeffnen(&aufruf.daten).map_err(text)?;
    let Some(_riegel) = riegel_nehmen(&aufruf.daten).map_err(text)? else {
        return Err(format!(
            "Auf {} läuft schon ein Dienst.",
            aufruf.daten.display()
        ));
    };
    let dienst = Dienst {
        ablage: Arc::new(ablage_oeffnen(&aufruf.daten)?),
        postfach: Arc::new(postfach),
        nanohive: Arc::new(Nanohive::neu(&aufruf.socket)?),
        takt: aufruf.takt,
        frist: RUNDE_FRIST,
    };
    tracing::info!(socket = %aufruf.socket.display(), "rustymail-kanal läuft");
    Err(dienst.laufen().await)
}

/// Was die Befehle brauchen: der Kern und die Ablage des Dienstes.
struct Umgebung {
    kern: Arc<Kern>,
    ablage: Ablage,
    daten: PathBuf,
}

impl Umgebung {
    fn oeffnen(aufruf: &Aufruf) -> Result<Self, String> {
        besitzer_pruefen(&aufruf.daten)?;
        Ok(Self {
            kern: Kernpostfach::oeffnen(&aufruf.daten)
                .and_then(|postfach| postfach.kern())
                .map_err(text)?,
            ablage: ablage_oeffnen(&aufruf.daten)?,
            daten: aufruf.daten.clone(),
        })
    }

    async fn gesucht(&self, adresse: &str) -> Result<Option<String>, String> {
        let gesucht = adresse.trim().to_lowercase();
        Ok(self
            .kern
            .konten()
            .await
            .map_err(text)?
            .into_iter()
            .find(|konto| konto.adresse.trim().to_lowercase() == gesucht)
            .map(|konto| konto.id))
    }

    async fn konto(&self, adresse: &str) -> Result<Kanalkonto, String> {
        let id = self
            .gesucht(adresse)
            .await?
            .ok_or_else(|| format!("Das Konto {adresse} gibt es hier nicht."))?;
        self.ablage
            .konto_aufnehmen(&id, adresse.trim())
            .map_err(text)?;
        self.ablage
            .konto(&id)
            .map_err(text)?
            .ok_or_else(|| "Das Konto steht nicht in kanal.sqlite3.".into())
    }

    /// Meldet sich beim Posteingang an. Scheitert es, ändert sich nichts. Der
    /// Postausgang bleibt ungeprüft, der Dienst sendet nie.
    async fn pruefen(&self, entwurf: &Kontoentwurf) -> Result<(), String> {
        let pruefung =
            tokio::time::timeout(Duration::from_secs(60), self.kern.empfang_pruefen(entwurf));
        let grund = match pruefung.await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(fehler)) => ohne_geheimnis(&fehler.to_string(), Some(&entwurf.geheimnis)),
            Err(_) => "Der Mailserver antwortet nicht.".into(),
        };
        Err(format!("{grund} — nichts geändert."))
    }

    async fn einrichten(&self, entwurf: Kontoentwurf) -> Result<String, String> {
        let adresse = entwurf.adresse.clone();
        if self.gesucht(&adresse).await?.is_some() {
            return Err(format!(
                "Das Konto {adresse} gibt es schon. Nichts geändert."
            ));
        }
        self.pruefen(&entwurf).await?;
        let id = self.kern.konto_anlegen(entwurf).await.map_err(text)?;
        self.ablage.konto_aufnehmen(&id, &adresse).map_err(text)?;
        Ok(format!(
            "{adresse} ist eingerichtet und ausgeschaltet. nanohive erfährt nur Adresse und \
             Zustand.\nEinschalten: rustymail-kanal konto an {adresse}\n\
             Die Datei mit dem Passwort jetzt löschen (shred -u)."
        ))
    }

    async fn passwort(&self, adresse: &str, passwort: String) -> Result<String, String> {
        let konto = self.konto(adresse).await?;
        let da = self
            .kern
            .konto_einstellungen(konto.konto_id.clone())
            .await
            .map_err(text)?;
        self.pruefen(&Kontoentwurf {
            beschriftung: da.beschriftung.clone(),
            adresse: da.adresse.clone(),
            absendername: da.absendername.clone(),
            protokoll: da.protokoll,
            verbindung: da.verbindung.clone(),
            geheimnis: passwort.clone(),
        })
        .await?;
        self.kern
            .konto_bearbeiten(
                konto.konto_id,
                Kontoaenderung {
                    beschriftung: da.beschriftung,
                    adresse: da.adresse,
                    absendername: da.absendername,
                    protokoll: da.protokoll,
                    verbindung: da.verbindung,
                    geheimnis: Some(passwort),
                },
            )
            .await
            .map_err(text)?;
        Ok(format!(
            "Das Passwort von {adresse} ist erneuert. Ein laufender Dienst nimmt es innerhalb \
             von fünf Minuten, nach einem Neustart sofort."
        ))
    }

    async fn signatur(&self, adresse: &str, inhalt: String, html: bool) -> Result<String, String> {
        let id = self.konto(adresse).await?.konto_id;
        if html {
            let signatur = self
                .kern
                .html_signatur_setzen(id, inhalt)
                .await
                .map_err(text)?;
            let mut zeilen = vec![format!("{adresse} hat jetzt eine HTML-Signatur.")];
            zeilen.extend(signatur.hinweise);
            return Ok(zeilen.join("\n"));
        }
        let leer = inhalt.trim().is_empty();
        self.kern
            .signatur_setzen(id.clone(), (!leer).then_some(inhalt))
            .await
            .map_err(text)?;
        self.kern
            .signatur_art_setzen(id, Signaturart::Text)
            .await
            .map_err(text)?;
        Ok(if leer {
            format!("{adresse} hat keine Signatur mehr.")
        } else {
            format!("{adresse} hat jetzt eine Textsignatur.")
        })
    }

    async fn an(&self, adresse: &str, aufruf: &Aufruf) -> Result<String, String> {
        let konto = self.konto(adresse).await?;
        let id = konto.konto_id.clone();
        let zeuge = aufruf
            .zeuge
            .as_ref()
            .map(|(server, schreiber)| (server.as_str(), schreiber.as_str()));
        if konto.an
            && self
                .kern
                .marke_gilt(id.clone(), konto.marke.clone())
                .await
                .map_err(text)?
        {
            if let Some((server, schreiber)) = zeuge {
                self.ablage
                    .zeuge_setzen(&id, (server, schreiber))
                    .map_err(text)?;
                return Ok(format!(
                    "{adresse} war schon an. Der Empfangsserver ist jetzt {server} ({schreiber})."
                ));
            }
            return Ok(format!("{adresse} ist schon an."));
        }

        // Die eigene Marke kann von einem Abschalten ohne Netz noch dastehen.
        let (eigene, vorgeraet) = match self.kern.marke(id.clone()).await.map_err(text)? {
            Markenstand::An(marke) if Some(&marke.kennung) == konto.marke.as_ref() => (true, None),
            Markenstand::An(marke) => (false, Some(druckbar(&marke.geraet))),
            Markenstand::Aus | Markenstand::Unbekannt => (false, None),
        };
        let geraet = aufruf
            .geraet
            .clone()
            .or_else(rechnername)
            .ok_or("Der Rechnername ist nicht lesbar; nenne einen mit --geraet.")?;
        let kanal = aufruf
            .socket
            .file_stem()
            .map_or_else(|| "mail".into(), |name| name.to_string_lossy().into_owned());
        let marke = match self
            .kern
            .marke_setzen(id.clone(), geraet, kanal, aufruf.uebernehmen || eigene)
            .await
            .map_err(|fehler| match vorgeraet {
                Some(_) if aufruf.uebernehmen => format!("{fehler} — {ANGEFANGEN}"),
                _ => text(fehler),
            })? {
            Einschaltung::An(marke) => Some(marke),
            Einschaltung::OhneMarke if aufruf.ohne_marke => None,
            Einschaltung::OhneMarke => {
                return Err(format!("{adresse}: {OHNE_MARKE} Nichts geändert."));
            }
            Einschaltung::Belegt(fremde) => {
                return Err(format!(
                    "{adresse} holt schon „{}“ ab, seit {}. Nichts geändert. Mit --uebernehmen \
                     übernimmt dieses Gerät.",
                    druckbar(&fremde.geraet),
                    zeit(fremde.seit)
                ));
            }
        };

        // Wer eine fremde Marke ersetzt, wartet und holt nach. Auch, wenn sie
        // erst nach dem Nachsehen oben dazukam.
        let uebernahme = marke
            .as_ref()
            .filter(|marke| !eigene && (vorgeraet.is_some() || !marke.vorgaenger.is_empty()))
            .map(|marke| Uebernahme {
                ab: jetzt_ms() + UEBERNAHME_WARTET.as_millis() as i64,
                geraet: vorgeraet.unwrap_or_else(|| "unbekannt".into()),
                erbt: (!aufruf.vorhandene).then(|| marke.vorgaenger.clone()),
            });
        let marke = marke.map(|marke| marke.kennung);
        let eingeschaltet = self
            .stelle_beginnen(
                &id,
                marke.as_deref(),
                uebernahme.is_some(),
                aufruf.vorhandene,
            )
            .await
            .and_then(|stelle| {
                self.ablage
                    .uebernehmen(&id, marke.as_deref(), zeuge, &stelle, uebernahme.as_ref())
                    .map_err(text)
            });
        if let Err(grund) = eingeschaltet {
            if uebernahme.is_some() {
                // Ohne die Marke wüsste niemand mehr, was nachzuholen ist.
                return Err(format!("{grund} — {ANGEFANGEN}"));
            }
            // Sonst behauptete die Marke, dieses Gerät hole ab.
            if marke.is_some()
                && let Err(rest) = self.kern.marke_entfernen(id).await
            {
                return Err(format!(
                    "{grund} — nicht eingeschaltet. Die Marke blieb beim Server stehen: {rest}"
                ));
            }
            return Err(format!("{grund} — nicht eingeschaltet."));
        }

        let mut zeilen = vec![format!("{adresse} ist an."), HINWEIS.to_owned()];
        if let Some(uebernahme) = &uebernahme {
            zeilen.push(format!(
                "Übernommen von „{}“. Das Abholen beginnt um {}, damit das andere Gerät sicher \
                 fertig ist.",
                uebernahme.geraet,
                zeit(uebernahme.ab)
            ));
            zeilen.push(if aufruf.vorhandene {
                "Mit --vorhandene gehen auch Mails hinaus, die das andere Gerät schon \
                 weitergegeben hat."
                    .into()
            } else {
                "Was das andere Gerät bis dahin offen ließ, holt der Dienst nach. Was dabei \
                 unklar bleibt, nennt „status“."
                    .into()
            });
        }
        if marke.is_none() {
            zeilen.push(
                "ACHTUNG, ohne Marke eingeschaltet: Niemand merkt, wenn ein zweites Gerät \
                 dasselbe Konto abholt. Dann bearbeiten zwei Agenten dieselbe Mail. Abschalten \
                 geht nur hier."
                    .into(),
            );
        }
        if zeuge.is_none() && konto.zeuge().is_none() {
            zeilen.push(
                "Ohne --empfangsserver und --schreiber gilt kein Absender als bewiesen, und jede Mail steht \
                 für sich."
                    .into(),
            );
        }
        Ok(zeilen.join("\n"))
    }

    /// Was ab jetzt als gesehen gilt. Bei einem frischen Einschalten liegt es
    /// gleich auch beim Server: Übernimmt jemand, bevor der Dienst läuft, zählte
    /// dort sonst alles, was hier als erledigt gilt.
    async fn stelle_beginnen(
        &self,
        konto_id: &str,
        marke: Option<&str>,
        uebernommen: bool,
        vorhandene: bool,
    ) -> Result<Eingangsstelle, String> {
        if vorhandene {
            // Eine leere Stelle kennt keine Mail, also sind alle neu.
            return Ok(Eingangsstelle::default());
        }
        let stelle = self.kern.eingang_vormerken(konto_id).await.map_err(text)?;
        if let (Some(marke), false) = (marke, uebernommen)
            && let Some(stand) = Uebergabestand::aus_stelle(&stelle, |_| false)
        {
            self.kern
                .stand_hinterlegen(konto_id, marke, &stand)
                .await
                .map_err(text)?;
        }
        Ok(stelle)
    }

    /// Erst hier aus, dann die Marke weg: Auch ohne Netz geht nichts mehr
    /// hinaus.
    async fn abschalten(&self, konto: &Kanalkonto) -> Result<Vec<String>, String> {
        let adresse = &konto.adresse;
        let war_an = self
            .ablage
            .ausschalten(&konto.konto_id, None, "Hier abgeschaltet.")
            .map_err(text)?;
        let mut zeilen = vec![if war_an {
            format!(
                "{adresse} ist aus. Was nanohive schon hat, holt das nicht zurück; freigegebene \
                 Antworten darauf legt der Dienst noch ab."
            )
        } else {
            format!("{adresse} war schon aus.")
        }];
        if konto.marke.is_some() {
            match self.marke_zuruecknehmen(konto).await {
                Ok(()) => self.ablage.marke_vergessen(&konto.konto_id).map_err(text)?,
                Err(grund) => zeilen.push(format!(
                    "Die Marke steht noch beim Server ({grund}). Andere Geräte halten dieses \
                     weiter für den Abholer; „konto aus“ noch einmal aufrufen."
                )),
            }
        }
        Ok(zeilen)
    }

    /// Nur die eigene: Hat inzwischen ein anderes Gerät übernommen, bleibt
    /// seine stehen.
    async fn marke_zuruecknehmen(&self, konto: &Kanalkonto) -> Result<(), String> {
        let id = konto.konto_id.clone();
        if let Markenstand::An(marke) = self.kern.marke(id.clone()).await.map_err(text)?
            && Some(&marke.kennung) == konto.marke.as_ref()
        {
            self.kern.marke_entfernen(id.clone()).await.map_err(text)?;
            // Bliebe er liegen, schadete er nicht: Gelesen wird nur der Stand
            // zu einer Marke.
            if let Err(rest) = self.kern.stand_loeschen(&id, &marke.kennung).await {
                tracing::warn!(%rest, "der Übergabestand blieb beim Server");
            }
        }
        Ok(())
    }

    async fn aus(&self, adresse: &str) -> Result<String, String> {
        let konto = self.konto(adresse).await?;
        Ok(self.abschalten(&konto).await?.join("\n"))
    }

    async fn entfernen(&self, adresse: &str) -> Result<String, String> {
        let konto = self.konto(adresse).await?;
        let mut zeilen = self.abschalten(&konto).await?;
        self.kern
            .konto_entfernen(konto.konto_id.clone())
            .await
            .map_err(text)?;
        self.ablage.konto_vergessen(&konto.konto_id).map_err(text)?;
        zeilen.push(format!(
            "{adresse} ist entfernt, samt Passwort. Im Postfach selbst ändert sich nichts."
        ));
        Ok(zeilen.join("\n"))
    }

    /// Fragt niemanden über das Netz: Es ist, was der Dienst zuletzt sah.
    async fn status(&self) -> Result<String, String> {
        for konto in self.kern.konten().await.map_err(text)? {
            self.ablage
                .konto_aufnehmen(&konto.id, &konto.adresse)
                .map_err(text)?;
        }
        let laeuft = riegel_nehmen(&self.daten).map_err(text)?.is_none();
        let nanohive = self.ablage.dienst(NANOHIVE).map_err(text)?;
        status_text(&self.ablage, laeuft, nanohive.as_deref()).map_err(text)
    }
}

fn status_text(ablage: &Ablage, laeuft: bool, nanohive: Option<&str>) -> rusqlite::Result<String> {
    let mut zeilen = vec![format!(
        "Dienst: {}",
        if laeuft { "läuft" } else { "läuft nicht" }
    )];
    if laeuft {
        let (wort, seit) = nanohive
            .and_then(|wert| wert.split_once(' '))
            .unwrap_or(("weg", "0"));
        zeilen.push(format!(
            "nanohive: {} seit {}",
            if wort == "da" {
                "erreichbar"
            } else {
                "nicht erreichbar"
            },
            zeit(seit.parse().unwrap_or(0))
        ));
    }
    let konten = ablage.konten()?;
    if konten.is_empty() {
        zeilen.push("Kein Konto eingerichtet.".into());
    }
    for konto in konten {
        zeilen.push(String::new());
        let seit = konto
            .seit
            .map(|seit| format!(" seit {}", zeit(seit)))
            .unwrap_or_default();
        zeilen.push(format!(
            "{}: {}{seit}",
            konto.adresse,
            if konto.an { "an" } else { "aus" }
        ));
        zeilen.push(format!("  bei nanohive: {}", konto.name));
        if let Some(grund) = &konto.aus_grund {
            zeilen.push(format!("  {grund}"));
        }
        if let (Some(stand), Some(am)) = (&konto.stand, konto.stand_am) {
            let wort = match stand.as_str() {
                "ok" => "erreichbar",
                "login_needed" => "Anmeldung abgelehnt",
                _ => "nicht erreichbar",
            };
            zeilen.push(format!("  Postfach: {wort} seit {}", zeit(am)));
        }
        if let Some(grund) = &konto.stand_grund {
            zeilen.push(format!("  {}", druckbar(grund)));
        }
        if let (true, Some(ab)) = (konto.an, konto.ab.filter(|ab| *ab > jetzt_ms())) {
            zeilen.push(format!(
                "  holt ab {} ab, übernommen von „{}“",
                zeit(ab),
                konto.vorgeraet.as_deref().unwrap_or("unbekannt")
            ));
        }
        if let (true, Some(hinweis)) = (konto.an, &konto.hinweis) {
            zeilen.push(format!("  {hinweis}"));
        }
        if konto.an && konto.marke.is_none() {
            zeilen.push(
                "  ACHTUNG, ohne Marke: Niemand merkt, wenn ein zweites Gerät dieses Konto abholt."
                    .into(),
            );
        }
        if konto.an {
            let schreiber = konto.schreiber.as_deref().unwrap_or("ohne Schreiber");
            zeilen.push(match &konto.empfangsserver {
                Some(server) if konto.zeuge().is_some() => {
                    format!("  Empfangsserver: {server} ({schreiber})")
                }
                Some(server) => format!(
                    "  Empfangsserver: {server} ({schreiber}), kein Absender gilt als bewiesen. \
                     Noch einmal „konto an“ mit --empfangsserver und --schreiber aufrufen."
                ),
                None => "  Empfangsserver: keiner, kein Absender gilt als bewiesen".into(),
            });
        }
        let (anzahl, letzte) = ablage.uebergebene(&konto.konto_id)?;
        let letzte = letzte
            .map(|am| format!(", zuletzt {}", zeit(am)))
            .unwrap_or_default();
        zeilen.push(format!(
            "  übergeben: {anzahl}{letzte}; offen: {}",
            ablage.offen(&konto.konto_id)?
        ));
        let beiseite = ablage.beiseite(&konto.konto_id)?;
        if !beiseite.is_empty() {
            zeilen.push(format!(
                "  beiseitegelegt: {} (liegen noch im Postfach)",
                beiseite.len()
            ));
        }
        for mail in beiseite.iter().take(20) {
            zeilen.push(format!(
                "    {} „{}“ {}",
                zeit(mail.am),
                mail.betreff
                    .as_deref()
                    .map_or_else(|| "Betreff unbekannt".into(), druckbar),
                druckbar(&mail.grund)
            ));
        }
    }
    Ok(zeilen.join("\n"))
}

/// Ein Betreff kommt von außen und könnte das Terminal umschalten.
fn druckbar(text: &str) -> String {
    text.chars()
        .map(|z| if z.is_control() { ' ' } else { z })
        .take(200)
        .collect()
}

fn zeit(ms: i64) -> String {
    DateTime::from_timestamp(ms / 1000)
        .to_rfc3339()
        .replace('T', " ")
        .replace('Z', " UTC")
}

fn text(fehler: impl std::fmt::Display) -> String {
    fehler.to_string()
}

fn ablage_oeffnen(daten: &Path) -> Result<Ablage, String> {
    Ablage::oeffnen(&daten.join("kanal.sqlite3"))
        .map_err(|fehler| format!("{}: {fehler}", daten.join("kanal.sqlite3").display()))
}

/// Legte root hier Dateien an, könnte der Dienst sie nicht mehr lesen.
fn besitzer_pruefen(daten: &Path) -> Result<(), String> {
    let (Ok(verzeichnis), Ok(selbst)) = (std::fs::metadata(daten), std::fs::metadata("/proc/self"))
    else {
        return Ok(());
    };
    if verzeichnis.uid() != selbst.uid() {
        return Err(format!(
            "{} gehört einem anderen Benutzer. Ruf den Befehl als dieser auf, etwa mit \
             sudo -u rustymail-kanal.",
            daten.display()
        ));
    }
    Ok(())
}

fn rechnername() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ablage::Abschluss;
    use mail_core::eingang::Eingangsmail;

    fn worte(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn optionen_stehen_wo_sie_wollen() {
        let aufruf = zerlegen(
            worte("--takt 5 konto an a@b.example --empfangsserver mx.b.example --schreiber stalwart --uebernehmen"),
            Some(OsStr::new("/srv/kanal")),
        )
        .unwrap();
        assert_eq!(aufruf.worte, ["konto", "an", "a@b.example"]);
        assert_eq!(aufruf.daten, Path::new("/srv/kanal"));
        assert_eq!(aufruf.takt, Duration::from_secs(5));
        assert_eq!(
            aufruf.zeuge,
            Some(("mx.b.example".into(), "stalwart".into()))
        );
        assert!(aufruf.uebernehmen && !aufruf.vorhandene && !aufruf.ohne_marke);
        for falsch in [
            "dienst --takt",
            "dienst --takt 0",
            "konto an a --ubernehmen",
        ] {
            assert!(zerlegen(worte(falsch), None).is_err(), "{falsch}");
        }
    }

    #[test]
    fn ein_empfangsserver_ohne_bekannten_schreiber_wird_abgelehnt() {
        for (optionen, grund) in [
            ("--empfangsserver mx.b.example", "braucht auch --schreiber"),
            ("--schreiber stalwart", "braucht auch --empfangsserver"),
            (
                "--empfangsserver mx.b.example --schreiber postfix",
                "Es gibt: stalwart",
            ),
            (
                "--empfangsserver mx.b.example --schreiber Stalwart",
                "Es gibt: stalwart",
            ),
            ("--schreiber postfix", "Es gibt: stalwart"),
        ] {
            let meldung = zerlegen(worte(&format!("konto an a@b.example {optionen}")), None)
                .expect_err(optionen);
            assert!(meldung.contains(grund), "{optionen}: {meldung}");
        }
        let ohne = zerlegen(worte("konto an a@b.example"), None).unwrap();
        assert_eq!(ohne.zeuge, None);
    }

    #[test]
    fn status_sagt_ob_ein_absender_bewiesen_werden_kann() {
        let ort = tempfile::tempdir().unwrap();
        let ablage = ablage_oeffnen(ort.path()).unwrap();
        ablage.konto_aufnehmen("k", "a@b.example").unwrap();
        ablage
            .einschalten("k", None, None, &Eingangsstelle::default())
            .unwrap();
        let status = || status_text(&ablage, false, None).unwrap();
        assert!(status().contains("Empfangsserver: keiner, kein Absender"));
        ablage
            .zeuge_setzen("k", ("mx.b.example", "stalwart"))
            .unwrap();
        assert!(status().contains("Empfangsserver: mx.b.example (stalwart)\n"));
        // Etwa von einer späteren Fassung.
        ablage
            .zeuge_setzen("k", ("mx.b.example", "anderer"))
            .unwrap();
        assert!(status().contains("mx.b.example (anderer), kein Absender gilt als bewiesen"));
    }

    #[test]
    fn status_nennt_was_beiseite_liegt_und_warum_ein_konto_aus_ist() {
        let ort = tempfile::tempdir().unwrap();
        let ablage = ablage_oeffnen(ort.path()).unwrap();
        ablage.konto_aufnehmen("k", "a@b.example").unwrap();
        ablage
            .einschalten("k", None, None, &Eingangsstelle::default())
            .unwrap();
        let mail = Eingangsmail {
            kennung: "1".into(),
            merkmal: String::new(),
        };
        let beiseite = Abschluss::Beiseite {
            id: Some("ab".into()),
            betreff: Some("Angebot\u{1b}[2J".into()),
            grund: "nanohive lehnt ab: 422".into(),
        };
        ablage.abschliessen("k", 1, &mail, &beiseite).unwrap();
        ablage.ausschalten("k", None, "Hier abgeschaltet.").unwrap();

        let text = status_text(&ablage, true, Some("da 1766232000000")).unwrap();
        for teil in [
            "Dienst: läuft",
            "nanohive: erreichbar seit 2025-12-20 12:00:00 UTC",
            "a@b.example: aus",
            "Hier abgeschaltet.",
            "„Angebot [2J“ nanohive lehnt ab: 422",
        ] {
            assert!(text.contains(teil), "„{teil}“ fehlt in:\n{text}");
        }
        assert!(!text.contains('\u{1b}'));
    }

    /// Ein JMAP-Konto hat keine Marke, und das steht fest, ohne den Server zu
    /// fragen.
    #[tokio::test]
    async fn ohne_marke_geht_nichts_an_bis_es_jemand_bestaetigt() {
        let ort = tempfile::tempdir().unwrap();
        let daten = ort.path().join("daten");
        let aufruf = |mehr: &str| {
            let daten = daten.display();
            zerlegen(
                worte(&format!(
                    "--daten {daten} --geraet hier konto an a@b.example{mehr}"
                )),
                None,
            )
            .unwrap()
        };
        let umgebung = Umgebung::oeffnen(&aufruf("")).unwrap();
        let entwurf = kontodatei::konto(
            "adresse=a@b.example\nprotokoll=jmap\nhost=127.0.0.1\nport=1\npasswort=x\n",
        )
        .unwrap();
        umgebung.kern.konto_anlegen(entwurf).await.unwrap();

        for optionen in ["", " --uebernehmen", " --vorhandene"] {
            let grund = verteilen(&aufruf(optionen)).await.unwrap_err();
            assert!(grund.contains("--ohne-marke"), "{optionen}: {grund}");
            assert!(grund.contains("zwei Agenten"), "{optionen}: {grund}");
            let konto = umgebung.konto("a@b.example").await.unwrap();
            assert!(!konto.an && konto.einschaltung == 0, "{optionen}");
        }
        // `--vorhandene`, weil hier kein Server ist, den es zu fragen gäbe.
        let meldung = verteilen(&aufruf(" --ohne-marke --vorhandene"))
            .await
            .unwrap();
        assert!(meldung.contains("ACHTUNG, ohne Marke"), "{meldung}");
        assert!(umgebung.konto("a@b.example").await.unwrap().an);
        let status = umgebung.status().await.unwrap();
        assert!(status.contains("ACHTUNG, ohne Marke"), "{status}");
    }

    #[test]
    fn status_sagt_wann_es_nach_dem_uebernehmen_losgeht_und_wie_es_ausging() {
        let ort = tempfile::tempdir().unwrap();
        let ablage = ablage_oeffnen(ort.path()).unwrap();
        ablage.konto_aufnehmen("k", "a@b.example").unwrap();
        let leer = Eingangsstelle::default();
        let uebernahme = Uebernahme {
            ab: jetzt_ms() + 60_000,
            geraet: "laptop".into(),
            erbt: Some(vec!["alt".into()]),
        };
        ablage
            .uebernehmen("k", Some("m"), None, &leer, Some(&uebernahme))
            .unwrap();
        let status = || status_text(&ablage, false, None).unwrap();
        assert!(status().contains("übernommen von „laptop“"), "{}", status());
        assert!(!status().contains("ohne Marke"));
        ablage
            .erbe_antreten("k", 1, &leer, &[], "", "Offene Mails: 3.")
            .unwrap();
        assert!(status().contains("Offene Mails: 3."), "{}", status());
        ablage.einschalten("k", Some("m"), None, &leer).unwrap();
        assert!(!status().contains("laptop") && !status().contains("Offene Mails"));
    }
}
