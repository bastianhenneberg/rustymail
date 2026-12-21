//! Prüft den Bereich „Vorschläge“ gegen ein echtes nanohive, ohne Oberfläche
//! und ohne Schlüsselbund (#11719). Ruft nur die Kern-Funktionen der App.
//!
//! ```sh
//! nanohive_pruefen <socket> <schluesseldatei> <konto> liste
//! nanohive_pruefen <socket> <schluesseldatei> <konto> ansicht <id|neuester>
//! nanohive_pruefen <socket> <schluesseldatei> <konto> ablehnen <id> <digest>
//! ```
//!
//! `<konto>` ist das Testkonto, wie der Kern es zeigt, etwa
//! `mail/abteilung_example.org-1a2b3c4d`. Nur seine Vorschläge zeigt das
//! Programm im Wortlaut und nur sie lehnt es ab. Von allen anderen, es kann
//! echte Post sein, stehen in der Ausgabe nur Kennung und Zeitpunkt.
//!
//! Die Schlüsseldatei wird nur gelesen, der Schlüssel nie ausgegeben.

use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Nanohiveort, Nanohivezugang, Tresor,
    Vorschlagsansicht, Vorschlagsfehler, Vorschlagsliste, Vorschlagszeile,
};

const AUFRUF: &str = "Aufruf: nanohive_pruefen <socket> <schluesseldatei> <konto> \
                      liste | ansicht <id|neuester> | ablehnen <id> <digest>";

/// Es gibt kein Konto, also braucht auch niemand Zugangsdaten.
struct Ohne;

impl Tresor for Ohne {
    fn lies(&self, _: String) -> Ergebnis<Option<String>> {
        Ok(None)
    }
    fn schreib(&self, _: String, _: String) -> Ergebnis<()> {
        Ok(())
    }
    fn loesche(&self, _: String) -> Ergebnis<()> {
        Ok(())
    }
}

impl EreignisHoerer for Ohne {
    fn hoere(&self, _: Ereignis) {}
}

/// Ein Kern mit eigenem, leerem Datenverzeichnis, wie ein eigenes Gerät.
struct Geraet {
    kern: Arc<Kern>,
    _ordner: tempfile::TempDir,
}

impl Geraet {
    /// Verbindet und liest einmal, wie die App beim Start.
    async fn neu(socket: &str, schluessel: &str) -> Result<Self, String> {
        let ordner = tempfile::tempdir().map_err(|fehler| fehler.to_string())?;
        let einrichtung = Einrichtung {
            datenverzeichnis: ordner.path().display().to_string(),
        };
        let kern = Kern::neu(einrichtung, Arc::new(Ohne), Arc::new(Ohne))
            .map_err(|fehler| fehler.to_string())?;
        let zugang = Nanohivezugang {
            ort: Nanohiveort::Socket {
                pfad: socket.to_owned(),
            },
            schluessel: schluessel.to_owned(),
        };
        kern.nanohive_verbinden(zugang).await.map_err(als_text)?;
        kern.vorschlaege_abgleichen().await.map_err(als_text)?;
        Ok(Self {
            kern,
            _ordner: ordner,
        })
    }

    async fn liste(&self) -> Result<Vorschlagsliste, String> {
        self.kern.vorschlaege().await.map_err(als_text)
    }

    /// Der Vorschlag, wenn er zum Testkonto gehört.
    async fn ansicht(&self, id: &str, konto: &str) -> Result<Vorschlagsansicht, String> {
        let ansicht = self.kern.vorschlag(id.to_owned()).await.map_err(als_text)?;
        if ansicht.zeile.konto != konto {
            return Err(format!("{id} gehört nicht zum Testkonto. Nichts getan."));
        }
        Ok(ansicht)
    }
}

fn als_text(fehler: Vorschlagsfehler) -> String {
    fehler.to_string()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let argumente: Vec<String> = std::env::args().skip(1).collect();
    let argumente: Vec<&str> = argumente.iter().map(String::as_str).collect();
    let [socket, datei, konto, ref befehl @ ..] = argumente[..] else {
        eprintln!("{AUFRUF}");
        return ExitCode::from(2);
    };
    let schluessel = match std::fs::read_to_string(datei) {
        Ok(inhalt) => inhalt.trim().to_owned(),
        Err(fehler) => {
            eprintln!("Fehler: {datei} ist nicht lesbar: {fehler}");
            return ExitCode::FAILURE;
        }
    };
    let ergebnis = match *befehl {
        ["liste"] => liste(socket, &schluessel, konto).await,
        ["ansicht", id] => ansicht(socket, &schluessel, konto, id).await,
        ["ablehnen", id, digest] => ablehnen(socket, &schluessel, konto, id, digest).await,
        _ => {
            eprintln!("{AUFRUF}");
            return ExitCode::from(2);
        }
    };
    match ergebnis {
        Ok(()) => ExitCode::SUCCESS,
        Err(grund) => {
            // Auch ein Fehlertext des Servers soll ihn nicht verraten.
            let grund = match schluessel.as_str() {
                "" => grund,
                geheim => grund.replace(geheim, "[Schlüssel]"),
            };
            eprintln!("Fehler: {grund}");
            ExitCode::FAILURE
        }
    }
}

async fn liste(socket: &str, schluessel: &str, konto: &str) -> Result<(), String> {
    let liste = Geraet::neu(socket, schluessel).await?.liste().await?;
    println!("eingerichtet: {}", liste.eingerichtet);
    println!("störung: {:?}", liste.stoerung);
    println!("gelesen: {}", liste.gelesen_am.is_some());
    println!("wartende: {}", liste.wartende.len());
    for zeile in &liste.wartende {
        zeigen(zeile, konto);
    }
    println!("unbeantwortet: {}", liste.unbeantwortet.len());
    for mail in &liste.unbeantwortet {
        let eigen = if mail.konto == konto {
            "Testkonto"
        } else {
            "anderes Konto"
        };
        println!(
            "  - {eigen}: {}, empfangen_am: {:?}",
            mail.stand, mail.empfangen_am
        );
    }
    Ok(())
}

fn zeigen(zeile: &Vorschlagszeile, konto: &str) {
    if zeile.konto == konto {
        println!("  - {zeile:#?}");
    } else {
        println!(
            "  - {}, anderes Konto, vorgeschlagen_am: {:?}",
            zeile.id, zeile.vorgeschlagen_am
        );
    }
}

async fn ansicht(socket: &str, schluessel: &str, konto: &str, id: &str) -> Result<(), String> {
    let geraet = Geraet::neu(socket, schluessel).await?;
    let id = if id == "neuester" {
        // Das älteste steht zuerst.
        geraet
            .liste()
            .await?
            .wartende
            .into_iter()
            .rfind(|zeile| zeile.konto == konto)
            .ok_or("Für das Testkonto wartet kein Vorschlag.")?
            .id
    } else {
        id.to_owned()
    };
    let ansicht = geraet.ansicht(&id, konto).await?;
    println!("{ansicht:#?}");
    println!("ID={id}");
    println!("DIGEST={}", ansicht.digest);
    match ansicht.ablehnen_gesperrt {
        None => Ok(()),
        Some(grund) => Err(format!("Ablehnen ist gesperrt: {grund}")),
    }
}

/// Lehnt ab und sieht nach, ob es wirkte. Ein zweiter Kern hat den Vorschlag
/// vorher gelesen, wie eine zweite App: Er muss erfahren, dass schon
/// entschieden ist.
async fn ablehnen(
    socket: &str,
    schluessel: &str,
    konto: &str,
    id: &str,
    digest: &str,
) -> Result<(), String> {
    let geraet = Geraet::neu(socket, schluessel).await?;
    let zweites = Geraet::neu(socket, schluessel).await?;
    geraet.ansicht(id, konto).await?;
    zweites.ansicht(id, konto).await?;

    let entscheiden = |kern: Arc<Kern>| async move {
        kern.vorschlag_ablehnen(id.to_owned(), digest.to_owned())
            .await
    };
    entscheiden(geraet.kern.clone()).await.map_err(als_text)?;
    println!("abgelehnt: {id}");

    geraet
        .kern
        .vorschlaege_abgleichen()
        .await
        .map_err(als_text)?;
    if geraet
        .liste()
        .await?
        .wartende
        .iter()
        .any(|zeile| zeile.id == id)
    {
        return Err("Nach dem Ablehnen wartet der Vorschlag immer noch.".to_owned());
    }
    println!("neu gelesen: wartet nicht mehr");

    match entscheiden(zweites.kern.clone()).await {
        Err(Vorschlagsfehler::SchonEntschieden { stand }) if stand == "abgelehnt" => {
            println!("zweites Gerät: schon entschieden ({stand})");
            Ok(())
        }
        anderes => Err(format!("Zweites Gerät, unerwartet: {anderes:?}")),
    }
}
