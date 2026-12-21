//! Die Protokollschicht: ein Vertrag, zwei Erfüllungen.
//!
//! IMAP und JMAP liefern dieselben Dinge auf unvereinbaren Wegen. IMAP ist
//! ordnerbasiert, zählt mit UIDs und kennt keinen Begriff von „Gespräch";
//! JMAP ist mengenbasiert, hat Thread-Kennungen und einen Zustandsstempel für
//! alles. Ein Kern, der beides direkt anspricht, bekommt an jeder Stelle eine
//! Verzweigung. Deshalb steht hier `Kontobackend` davor.
//!
//! Der Vertrag ist nach IMAP geschnitten, weil IMAP das schwächere Modell ist:
//! Was IMAP kann, kann JMAP nachbilden — umgekehrt nicht.

use std::collections::HashSet;

use async_trait::async_trait;

pub mod anhang;
pub mod bezug;
pub mod bild;
pub mod imap;
pub mod jmap;
pub mod oauth;
pub mod protokoll;
pub mod rolle;
pub mod sasl;
pub mod tls;
pub mod zeitpunkt;

// async-imap meldet auf `trace` jede gesendete Zeile, auch die Anmeldung mit
// Passwort oder Token. Das Merkmal `max_level_debug` (Cargo.toml des
// Arbeitsbereichs) nimmt diese Aufrufe beim Bauen heraus; fiele es weg, soll
// der Bau scheitern und nicht erst jemand sein Passwort im Log finden.
const _: () = assert!(
    log::STATIC_MAX_LEVEL as usize <= log::LevelFilter::Debug as usize,
    "`log` muss mit `max_level_debug` gebaut werden"
);

#[derive(Debug, Clone)]
pub struct Zugang {
    pub host: String,
    pub port: u16,
    pub benutzer: String,
    /// Passwort oder OAuth2-Zugriffstoken. Kommt vom `Tresor` der Plattform
    /// und wird hier nur durchgereicht, nie abgelegt.
    pub geheimnis: String,
    pub verschluesselung: Verschluesselung,
    /// Wie angemeldet wird. Entscheidet, wie `geheimnis` zu lesen ist.
    pub anmeldeart: Anmeldeart,
    /// Wohin gesendet wird. Eigene Angabe, weil Postausgang und Posteingang
    /// bei fast jedem Anbieter auf verschiedenen Rechnern liegen
    /// (`imap.example.de` gegen `smtp.example.de`) — und bei manchen auf
    /// verschiedenen Ports desselben.
    pub senden: Option<Sendeziel>,
}

#[derive(Debug, Clone)]
pub struct Sendeziel {
    pub host: String,
    pub port: u16,
    pub verschluesselung: Verschluesselung,
}

/// Woher ein Backend sein Zugriffstoken bekommt, wenn `Anmeldeart::XOauth2`
/// gilt.
///
/// Ein festes Token im `Zugang` reicht nicht: Es läuft nach rund einer Stunde
/// ab, das Backend lebt aber so lange wie die App und meldet sich dabei immer
/// wieder neu an (Leerlauf, IDLE, Senden). Es fragt deshalb vor JEDER
/// Anmeldung hier nach; wer antwortet, erneuert bei Bedarf.
#[async_trait]
pub trait Tokenquelle: Send + Sync {
    /// Ein Token, das noch eine Weile gilt.
    async fn token(&self) -> Ergebnis<String>;

    /// Der Server hat `abgelehnt` nicht angenommen. Ein neues Token — oder
    /// `None`, wenn ein weiteres nichts ändern würde. Dann gilt die Ablehnung.
    async fn nach_ablehnung(&self, abgelehnt: &str) -> Ergebnis<Option<String>>;
}

/// Wie sich der Client ausweist.
///
/// Der Unterschied ist nicht bloss ein anderer Befehl: Bei `Passwort` steht
/// im Tresor ein Passwort, das jahrelang gilt. Bei `XOauth2` wird ein
/// **Zugriffstoken** gebraucht, das nach einer Stunde abläuft und erneuert
/// werden muss (siehe `Tokenquelle`) — wer das übersieht, baut einen Client,
/// der nach einer Stunde stumm aufhört zu arbeiten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anmeldeart {
    #[default]
    Passwort,
    /// SASL XOAUTH2. Das, was Gmail und Outlook verlangen — beide nehmen
    /// seit Jahren kein gewöhnliches Passwort mehr an.
    XOauth2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verschluesselung {
    /// Implizites TLS, Regelfall (993 / 465).
    Tls,
    /// Klartext mit anschließendem STARTTLS (143 / 587).
    Starttls,
}

#[derive(Debug, Clone)]
pub struct Ordner {
    /// Die Kennung, unter der der Server den Ordner anspricht. Bei IMAP der
    /// Pfad, bei JMAP die Mailbox-Id — deshalb eine Zeichenkette und keine
    /// Struktur.
    pub pfad: String,
    /// Der anzuzeigende Name. Bei IMAP der letzte Pfadteil, bei JMAP der
    /// Name der Mailbox.
    pub name: String,
    pub trenner: char,
    pub gesamt: u32,
    pub ungelesen: u32,
    /// Was der Server selbst über die Rolle sagt (SPECIAL-USE bei IMAP,
    /// `role` bei JMAP). Nicht aus dem Namen erraten: ein Ordner „Archiv"
    /// kann ein gewöhnlicher Ordner sein, und „[Gmail]/All Mail" ist keiner.
    pub rolle: Option<String>,
    /// IMAP-UIDVALIDITY. Ändert sie sich, ist jede gespeicherte UID dieses
    /// Ordners wertlos und der Ordner muss neu gelesen werden.
    pub uidvalidity: Option<u32>,
    pub highestmodseq: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Kopfzeilen {
    /// Die Kennung der Nachricht beim Server.
    ///
    /// Zeichenkette und nicht Zahl: IMAP hat UIDs, JMAP hat `Email/id` —
    /// und eine erfundene Zahl fuer JMAP waere eine Luege, die erst beim
    /// zweiten Abgleich auffliegt.
    pub kennung: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub betreff: String,
    /// Der Anzeigename des Absenders, entschlüsselt. `None`, wenn er fehlt.
    pub von_name: Option<String>,
    /// Seine Adresse.
    pub von: String,
    pub an: Vec<Anschrift>,
    pub kopie: Vec<Anschrift>,
    pub gesendet_am: i64,
    pub groesse: u32,
    pub flaggen: Vec<Flagge>,
}

/// Ein Empfänger. Der Name entschlüsselt, `None`, wenn er fehlt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anschrift {
    pub name: Option<String>,
    pub adresse: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flagge {
    Gelesen,
    Markiert,
    Beantwortet,
    Weitergeleitet,
    Entwurf,
    Geloescht,
    /// Alles, was der Server als eigenes Schlüsselwort führt.
    Eigen(String),
}

#[derive(Debug, Clone)]
pub struct Seite {
    pub kopfzeilen: Vec<Kopfzeilen>,
    /// Marke für die nächste Seite — oder `None`, wenn der Ordner durch ist.
    pub weiter_ab: Option<String>,
    /// Die UIDVALIDITY, die beim Lesen galt.
    ///
    /// Sie gehört an die Seite und nicht bloss in die Ordnerliste: Zwischen
    /// „Ordner auflisten" und „Kopfzeilen holen" kann sie sich ändern, und
    /// dann beschreiben die gelieferten UIDs einen anderen Bestand als den,
    /// den der Aufrufer gespeichert hat.
    pub uidvalidity: Option<u32>,
    /// Der Stand des Ordners, der zu diesen Kopfzeilen gehört — nur auf der
    /// ersten Seite (ohne `marke`), denn nur von dort aus beginnt der nächste
    /// Abgleich. Genommen VOR dem Lesen: Was dazwischen geschieht, liefert
    /// der nächste Abgleich noch einmal, statt es zu verschlucken.
    pub stand: Option<Stand>,
}

/// Woran ein Ordner sich beim nächsten Abgleich messen lässt.
///
/// Ohne ihn ist jeder Abgleich ein vollständiger Durchlauf — 200 Kopfzeilen,
/// auch wenn sich nichts getan hat. Jedes Feld ist optional, weil jedes
/// Protokoll nur einen Teil liefert: IMAP die Zähler, JMAP den `state`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stand {
    /// IMAP-UIDVALIDITY. Weicht sie ab, ist der ganze Stand wertlos.
    pub uidvalidity: Option<u32>,
    /// IMAP-UIDNEXT: Alles ab hier ist neu.
    pub uidnext: Option<u32>,
    /// IMAP-EXISTS: Wie viele Nachrichten der Ordner beim Server hatte.
    pub anzahl: Option<u32>,
    /// IMAP-HIGHESTMODSEQ (CONDSTORE). Nur Server mit CONDSTORE liefern ihn.
    pub highestmodseq: Option<u64>,
    /// JMAP-`state` der Email-Objekte.
    pub zustand: Option<String>,
}

/// Ältere Nachrichten eines Ordners, die der Aufrufer noch nicht hat.
#[derive(Debug, Clone)]
pub struct Nachschub {
    /// Neueste zuerst.
    pub kopfzeilen: Vec<Kopfzeilen>,
    /// Damit hat der Aufrufer alles: Dahinter fehlt nichts mehr.
    pub vollstaendig: bool,
    /// Zu welchem Bestand die Kennungen gehören (nur IMAP).
    pub uidvalidity: Option<u32>,
}

/// Welche Kennungen als Nächstes zu holen sind — höchstens `anzahl`, und ob
/// es damit alle sind. `absteigend`: die Kennungen des Ordners, neueste
/// zuerst.
///
/// Was VOR der ersten bekannten steht, zählt nicht als fehlend: Das ist seit
/// dem letzten Abgleich angekommen und gehört ihm. Holte es jemand anderes,
/// wäre es danach bekannt und würde nie als neue Post gemeldet.
pub fn was_fehlt(
    absteigend: impl IntoIterator<Item = String>,
    bekannte: &HashSet<String>,
    nochmal: &HashSet<String>,
    anzahl: u32,
) -> (Vec<String>, bool) {
    let mut fehlt: Vec<String> = absteigend
        .into_iter()
        .skip_while(|kennung| !bekannte.contains(kennung))
        .filter(|kennung| !bekannte.contains(kennung) || nochmal.contains(kennung))
        .take(anzahl as usize + 1)
        .collect();
    let alle = fehlt.len() <= anzahl as usize;
    fehlt.truncate(anzahl as usize);
    (fehlt, alle)
}

/// Kennungen eines Ordners, die älteste Mail zuerst.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kennungsliste {
    pub kennungen: Vec<String>,
    /// Zu welchem Bestand sie gehören (nur IMAP).
    pub uidvalidity: Option<u32>,
    /// Ab hier fragt `neue_kennungen` weiter. Bei IMAP die UID nach der
    /// höchsten GESEHENEN, nicht UIDNEXT: Mehr als gesehen ist nicht belegt.
    /// Bei JMAP der `state`. `None`: Der Server gibt keine her.
    pub marke: Option<String>,
}

/// Was beim Holen einer bestimmten Mail herauskam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rohfund {
    Da(Vec<u8>),
    /// Der Ordner hat sie nicht mehr.
    Weg,
    /// Andere UIDVALIDITY: Die Kennung meint jetzt eine fremde Mail.
    AndererBestand,
}

/// SHA-256 als Hexzahl.
pub fn pruefsumme(daten: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, daten)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Was sich in einem Ordner seit einem `Stand` getan hat.
#[derive(Debug, Clone, Default)]
pub struct Aenderungen {
    /// Nachrichten, die neu im Ordner sind — oder deren Kopfzeilen der
    /// Server ohnehin mitliefert (JMAP). Sie werden eingeordnet wie beim
    /// vollen Abgleich.
    pub kopfzeilen: Vec<Kopfzeilen>,
    /// Bekannte Nachrichten mit ihrem JETZIGEN Flaggenstand — vollständig,
    /// nicht als Unterschied. Ein Unterschied liesse sich nur gegen einen
    /// Stand rechnen, den die Warteschlange gerade verändert.
    pub flaggen: Vec<(String, Vec<Flagge>)>,
    /// Kennungen, die der Ordner nicht mehr hat: gelöscht oder verschoben.
    pub entfernt: Vec<String>,
    /// Der Stand nach diesen Änderungen.
    pub stand: Stand,
}

#[derive(Debug, thiserror::Error)]
pub enum Protokollfehler {
    #[error("nicht erreichbar: {0}")]
    NichtErreichbar(String),
    #[error("Anmeldung abgelehnt: {0}")]
    AnmeldungAbgelehnt(String),
    #[error("Server antwortet unerwartet: {0}")]
    Unerwartet(String),
    #[error("noch nicht gebaut: {0}")]
    NochNichtGebaut(&'static str),
}

pub type Ergebnis<T> = Result<T, Protokollfehler>;

/// Was eine `Klingel` nach dem Warten zu sagen hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meldung {
    /// Der Server hat etwas gemeldet: neue Post, geänderte Flaggen,
    /// Verschwundenes. Was genau, sagt der nächste Abgleich — die Klingel
    /// läutet nur.
    Geaendert,
    /// Die Wartezeit ist um, ohne dass etwas kam. Die Verbindung steht noch;
    /// wer weiter warten will, ruft `warten` noch einmal (und erneuert damit
    /// bei IMAP das IDLE, bevor der Server es nach 30 Minuten verwirft).
    Still,
}

/// Ein Weg, auf dem der Server von sich aus meldet, dass sich etwas getan
/// hat — IMAP IDLE (RFC 2177) oder JMAP-Push über Server-Sent Events
/// (RFC 8620 §7.3).
///
/// Sie hat eine **eigene** Verbindung. Auf der gemerkten Verbindung des
/// Backends liefe sonst jeder Befehl hinter dem IDLE an, das nie von selbst
/// endet.
///
/// Ein Fehler heisst: Die Verbindung ist weg. Die Klingel ist danach nicht
/// mehr zu gebrauchen; wer weiter hören will, holt eine neue. Ebenso, wenn
/// ein `warten` abgebrochen (fallengelassen) wird — mitten im IDLE weiss
/// niemand, in welchem Zustand die Verbindung steht.
#[async_trait]
pub trait Klingel: Send {
    async fn warten(&mut self, hoechstens: std::time::Duration) -> Ergebnis<Meldung>;
}

/// Wo eine Nachricht in ihrem Ordner liegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fundort {
    pub kennung: String,
    /// Zu welchem Bestand die Kennung gehört (nur IMAP).
    pub uidvalidity: Option<u32>,
}

/// Was die Suche nach einer Message-ID im Ordner ergab.
///
/// Nicht gefunden heisst zweierlei: Wer den ganzen Ordner gesehen hat, weiss,
/// dass sie nicht da ist. Wer nur die neuesten gesehen hat (Stalwart
/// durchsucht die Kopfzeile nicht, #1964), weiss es nicht. Darauf hin etwas
/// ein zweites Mal ablegen hiesse, es womöglich zu verdoppeln.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fundlage {
    /// Liegt dort, einmal oder öfter. Nie leer.
    Gefunden(Vec<Fundort>),
    /// Der ganze Ordner ist befragt: Sie liegt nicht dort.
    NichtDa,
    /// Nicht gefunden, aber nicht der ganze Ordner befragt.
    Unklar,
}

impl Fundlage {
    /// Aus den Fundorten einer Suche, die den ganzen Ordner erfasst hat.
    pub fn aus(fundorte: Vec<Fundort>) -> Self {
        if fundorte.is_empty() {
            Self::NichtDa
        } else {
            Self::Gefunden(fundorte)
        }
    }

    /// Wo sie liegt; leer bei `NichtDa` und `Unklar`.
    pub fn fundorte(self) -> Vec<Fundort> {
        match self {
            Self::Gefunden(fundorte) => fundorte,
            Self::NichtDa | Self::Unklar => Vec::new(),
        }
    }
}

/// Eine Nachricht, die die Suche beim Server gefunden hat, mit dem Ordner,
/// in dem sie liegt. Liegt dieselbe Email (JMAP) in zwei Mailboxen, sind das
/// zwei Funde — lokal sind es auch zwei Nachrichten.
#[derive(Debug, Clone)]
pub struct Serverfund {
    pub pfad: String,
    pub kopfzeilen: Kopfzeilen,
    /// Zu welchem Bestand die Kennung gehört (nur IMAP). Der Aufrufer legt
    /// den Fund nur ab, wenn sie zu seiner gemerkten passt.
    pub uidvalidity: Option<u32>,
}

/// Was eine Suche beim Server ergeben hat.
#[derive(Debug, Clone, Default)]
pub struct Serversuche {
    pub funde: Vec<Serverfund>,
    /// Ordner, die den Suchbefehl abgelehnt haben (IMAP `NO`/`BAD`, etwa ein
    /// Ordner, den der Server gerade nicht öffnen mag, oder ein Zeichensatz,
    /// den er nicht kennt). Die übrigen sind trotzdem durchsucht.
    pub abgelehnt: Vec<String>,
}

/// Was unter einer Notiz am Konto steht (`Kontobackend::kontonotiz`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kontonotiz {
    /// Dieser Server kennt keine solchen Notizen.
    KannNicht,
    Leer,
    Wert(String),
}

/// Was der Kern von einem Postfach braucht — und nicht mehr.
#[async_trait]
pub trait Kontobackend: Send + Sync {
    async fn ordner(&self) -> Ergebnis<Vec<Ordner>>;

    /// Kopfzeilen ab `ab_uid` absteigend, höchstens `anzahl`. Absteigend,
    /// weil jede Oberfläche mit der neuesten Nachricht anfängt.
    async fn kopfzeilen(&self, pfad: &str, marke: Option<&str>, anzahl: u32) -> Ergebnis<Seite>;

    /// Was sich seit `stand` geändert hat — statt alles neu zu holen.
    ///
    /// `bekannte` sind die Kennungen, die der Aufrufer in diesem Ordner
    /// gespeichert hat. Nur über sie kann ein Server ohne Änderungsprotokoll
    /// (IMAP ohne CONDSTORE/QRESYNC) sagen, was verschwunden ist.
    ///
    /// `None` heisst: Das lässt sich nicht sagen — kein Stand, ein anderer
    /// Ordner (UIDVALIDITY), zu viel Neues, oder der Server kann es nicht
    /// berechnen. Dann gleicht der Aufrufer vollständig ab. Die Vorgabe tut
    /// genau das, damit eine Erfüllung ohne Änderungsweg richtig bleibt.
    async fn aenderungen(
        &self,
        _pfad: &str,
        _stand: &Stand,
        _bekannte: &[String],
    ) -> Ergebnis<Option<Aenderungen>> {
        Ok(None)
    }

    /// Die neuesten Nachrichten des Ordners, die nicht in `bekannte` stehen,
    /// höchstens `anzahl` — zum Nachholen älterer Post. Was in `nochmal`
    /// steht, wird trotzdem geholt (siehe `was_fehlt`).
    ///
    /// Gefragt wird nach dem, was fehlt, und nicht ab einer Stelle: Der
    /// Bestand des Aufrufers kann Lücken haben.
    async fn fehlende(
        &self,
        _pfad: &str,
        _bekannte: &HashSet<String>,
        _nochmal: &HashSet<String>,
        _anzahl: u32,
    ) -> Ergebnis<Nachschub> {
        Err(Protokollfehler::NochNichtGebaut("Ältere Mails nachholen"))
    }

    /// Alle Kennungen des Ordners. Anders als `kopfzeilen` nie nur ein
    /// Fenster, und eine Ablehnung ist ein Fehler, nie ein leerer Ordner: Wer
    /// danach entscheidet, was alt ist, hielte sonst alles für neu.
    async fn kennungen(&self, _pfad: &str) -> Ergebnis<Kennungsliste> {
        Err(Protokollfehler::NochNichtGebaut("Alle Kennungen"))
    }

    /// Was seit `marke` in den Ordner gekommen ist, auch Hineinverschobenes.
    /// Darf Bekanntes noch einmal nennen. `None`: Das lässt sich von dort aus
    /// nicht sagen, dann hilft nur `kennungen`.
    async fn neue_kennungen(
        &self,
        _pfad: &str,
        _uidvalidity: Option<u32>,
        _marke: &str,
    ) -> Ergebnis<Option<Kennungsliste>> {
        Ok(None)
    }

    /// Die Kopfzeilen bestimmter Nachrichten, in beliebiger Reihenfolge. Was
    /// es nicht mehr gibt, fehlt. `None`: Der Ordner hat einen anderen
    /// Bestand als `uidvalidity`.
    async fn kopfzeilen_von(
        &self,
        _pfad: &str,
        _uidvalidity: Option<u32>,
        _kennungen: &[String],
    ) -> Ergebnis<Option<Vec<Kopfzeilen>>> {
        Err(Protokollfehler::NochNichtGebaut("Kopfzeilen nach Kennung"))
    }

    /// Wie `rohfassung`, aber nur, wenn die Nachricht noch dort liegt.
    async fn rohfassung_von(&self, _pfad: &str, _fundort: &Fundort) -> Ergebnis<Rohfund> {
        Err(Protokollfehler::NochNichtGebaut("Rohfassung am Fundort"))
    }

    /// Welche dieser Nachrichten einen Anhang haben (Regel: `anhang`), ohne
    /// ihren Inhalt zu holen. Worüber der Server nichts sagt, fehlt in der
    /// Antwort; die Vorgabe sagt über nichts etwas.
    async fn mit_anhang(
        &self,
        _pfad: &str,
        _kennungen: &[String],
    ) -> Ergebnis<Vec<(String, bool)>> {
        Ok(Vec::new())
    }

    /// Eine Klingel für den Ordner `pfad` — oder `None`, wenn der Server
    /// nichts von sich aus meldet (kein IDLE, keine `eventSourceUrl`). Dann
    /// bleibt dem Aufrufer nur, im Takt zu fragen; die Vorgabe sagt genau
    /// das. Bei JMAP gilt sie für das ganze Konto, `pfad` ist dort ohne
    /// Belang.
    async fn klingel(&self, _pfad: &str) -> Ergebnis<Option<Box<dyn Klingel>>> {
        Ok(None)
    }

    /// Die vollständige Nachricht als RFC-5322-Rohfassung. Geparst wird
    /// einmal, im Kern, mit `mail-parser` — nicht zweimal verschieden.
    async fn rohfassung(&self, pfad: &str, kennung: &str) -> Ergebnis<Vec<u8>>;

    async fn flaggen_setzen(&self, pfad: &str, kennung: &str, setzen: &[Flagge], loeschen: &[Flagge]) -> Ergebnis<()>;

    async fn verschieben(&self, von: &str, kennung: &str, nach: &str) -> Ergebnis<()>;

    /// Eine Nachricht in einen Ordner legen (IMAP APPEND).
    ///
    /// `empfangen_am` MUSS mitgegeben werden: Ohne internaldate setzt der
    /// Server den Zeitpunkt des Einlegens, und jede kopierte Nachricht trägt
    /// dann das Datum des Umzugstags statt ihres eigenen.
    ///
    /// Gibt KEINE Kennung zurück: Ohne die Erweiterung UIDPLUS verrät der
    /// Server die UID der eingelegten Nachricht nicht, und eine erfundene
    /// wäre schlimmer als keine.
    async fn anhaengen(&self, pfad: &str, roh: &[u8], empfangen_am: i64, flaggen: &[Flagge]) -> Ergebnis<()>;

    /// Wie `anhaengen`, und sagt, wo die Nachricht jetzt liegt. Für
    /// Entwürfe: Deren nächste Fassung muss die vorige wieder wegräumen.
    ///
    /// `message_id` (ohne spitze Klammern) muss je Aufruf einmalig sein und in
    /// `roh` stehen; darüber wird sie wiedergefunden. `None` heisst: Sie
    /// liegt dort, aber der Server verrät nicht wo. Das ist kein Fehler —
    /// wer es dafür hielte, legte sie ein zweites Mal ein.
    async fn anhaengen_und_finden(
        &self,
        pfad: &str,
        roh: &[u8],
        empfangen_am: i64,
        flaggen: &[Flagge],
        message_id: &str,
    ) -> Ergebnis<Option<Fundort>> {
        self.anhaengen(pfad, roh, empfangen_am, flaggen).await?;
        Ok(self
            .nach_message_id(pfad, message_id)
            .await
            .map(Fundlage::fundorte)
            .unwrap_or_default()
            .into_iter()
            .next())
    }

    /// Alle Nachrichten des Ordners mit genau dieser Message-Id (ohne
    /// spitze Klammern). `Unklar`, wenn der Server nicht den ganzen Ordner
    /// befragen liess.
    async fn nach_message_id(&self, pfad: &str, message_id: &str) -> Ergebnis<Fundlage>;

    /// Löscht EINE Nachricht endgültig, ohne Papierkorb. Kann der Server
    /// nicht gezielt löschen (IMAP ohne UIDPLUS), wird sie nur als gelöscht
    /// markiert — ein nacktes EXPUNGE nähme Fremdes mit. Nur für überholte
    /// Fassungen eigener Entwürfe — alles andere wird verschoben.
    ///
    /// Bei Gmail (X-GM-EXT-1) führt „endgültig" über den Papierkorb: Ein
    /// EXPUNGE im Entwürfe-Ordner nähme dort nur das Label weg.
    ///
    /// `false` heisst: nicht gelöscht, weil der Ordner inzwischen einen
    /// anderen Bestand hat und die Kennung eine fremde Nachricht träfe. Gibt
    /// es die Nachricht nicht mehr, ist das ein Erfolg.
    async fn endgueltig_loeschen(&self, pfad: &str, fundort: &Fundort) -> Ergebnis<bool>;

    /// Legt den Entwürfe-Ordner an und gibt seine Kennung zurück. Nur rufen,
    /// wenn der Server keinen hat.
    async fn entwuerfe_ordner_anlegen(&self) -> Ergebnis<String>;

    /// Legt den Gesendet-Ordner an und gibt seine Kennung zurück. Nur rufen,
    /// wenn der Server keinen hat. Ohne ihn liegt keine Kopie des Gesendeten
    /// beim Server — und nach einem Absturz beim Senden lässt sich nicht
    /// mehr feststellen, ob die Mail draussen ist (Bug #1851).
    async fn gesendet_ordner_anlegen(&self) -> Ergebnis<String> {
        Err(Protokollfehler::NochNichtGebaut("Gesendet-Ordner anlegen"))
    }

    /// Legt einen gewöhnlichen Ordner auf oberster Ebene an (ohne Rolle) und
    /// gibt seine Kennung zurück — bei IMAP den Pfad, bei JMAP die Id. Gibt
    /// es ihn schon, ist das kein Fehler. Nur ASCII-Namen: Für alles andere
    /// bräuchte IMAP modifiziertes UTF-7.
    async fn ordner_sicherstellen(&self, _name: &str) -> Ergebnis<String> {
        Err(Protokollfehler::NochNichtGebaut("Ordner anlegen"))
    }

    /// Behält der Ordner eigene Schlüsselwörter wie `$schlummer-…`? Bei IMAP
    /// nur, wenn PERMANENTFLAGS `\*` enthält — Exchange etwa lässt das
    /// meist nicht zu. Ohne Antwort: nein. Wer nicht weiß, ob ein Wort
    /// hält, verlässt sich nicht darauf.
    async fn eigene_schluesselwoerter(&self, _pfad: &str) -> Ergebnis<bool> {
        Ok(false)
    }

    /// Eine kleine Notiz am Konto, die jedes Gerät sieht, aber kein
    /// Mailprogramm zeigt (IMAP METADATA, RFC 5464, privater Eintrag). Ein
    /// Fehler heißt nie „leer“.
    ///
    /// Die Vorgabe „kann nicht“ gilt auch für JMAP: Die Entsprechung dort
    /// (`urn:ietf:params:jmap:metadata`) ist noch ein Entwurf.
    async fn kontonotiz(&self, _schluessel: &str) -> Ergebnis<Kontonotiz> {
        Ok(Kontonotiz::KannNicht)
    }

    /// Schreibt die Notiz, `None` löscht sie. Es gibt keine Bedingung wie
    /// „nur, wenn leer“: Wer zuletzt schreibt, dessen Wert steht da.
    /// `false`: Der Server kann es nicht, geschrieben ist nichts. `wert`
    /// darf nur druckbares ASCII ohne `"` und `\` enthalten.
    async fn kontonotiz_setzen(&self, _schluessel: &str, _wert: Option<&str>) -> Ergebnis<bool> {
        Ok(false)
    }

    /// Sucht beim Server in den Ordnern `pfade` nach `abfrage` — für Mails,
    /// die lokal nicht liegen. Höchstens `anzahl` Funde je Ordner (IMAP) bzw.
    /// insgesamt (JMAP), die neuesten zuerst.
    ///
    /// Die Eingabe geht so hinaus, wie sie getippt wurde: Der Server faltet
    /// keine Umlaute wie die lokale Suche. Schickten wir die Suchform
    /// („grusse"), fände er die Mail nicht, in der „Grüße" steht. Mehrere
    /// Wörter müssen alle vorkommen, gleich wo. Ein Ordner, der den Befehl
    /// ablehnt, steht in `abgelehnt` und bricht die Suche nicht ab.
    async fn suchen(
        &self,
        _pfade: &[String],
        _abfrage: &str,
        _anzahl: u32,
    ) -> Ergebnis<Serversuche> {
        Err(Protokollfehler::NochNichtGebaut("Suche auf dem Server"))
    }

    /// Verschickt eine fertige Nachricht.
    ///
    /// `absender` ist der Umschlag-Absender (SMTP `MAIL FROM`), nicht die
    /// `From:`-Kopfzeile. Die beiden dürfen auseinandergehen — bei
    /// Verteilern und Weiterleitungen tun sie das regelmässig — und ein
    /// Server, der prüft, prüft den Umschlag.
    async fn senden(&self, roh: &[u8], absender: &str, empfaenger: &[String]) -> Ergebnis<()>;

    /// Anmelden, ohne etwas zu verändern — für „Verbindung prüfen". Prüft
    /// beide Richtungen: Ein Konto, das liest, aber nicht senden kann, fällt
    /// sonst erst beim ersten Absenden auf, mit einer fertig geschriebenen
    /// Mail in der Hand.
    async fn pruefen(&self) -> Ergebnis<()> {
        self.ordner().await.map(|_| ())
    }
}
