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

pub mod attachment;
pub mod image;
pub mod imap;
pub mod jmap;
pub mod logging;
pub mod oauth;
pub mod reference;
pub mod role;
pub mod sasl;
pub mod timestamp;
pub mod tls;

// async-imap meldet auf `trace` jede gesendete Zeile, auch die Anmeldung mit
// Passwort oder Token. Das Merkmal `max_level_debug` (Cargo.toml des
// Arbeitsbereichs) nimmt diese Aufrufe beim Bauen heraus; fiele es weg, soll
// der Bau scheitern und nicht erst jemand sein Passwort im Log finden.
const _: () = assert!(
    log::STATIC_MAX_LEVEL as usize <= log::LevelFilter::Debug as usize,
    "`log` muss mit `max_level_debug` gebaut werden"
);

#[derive(Debug, Clone)]
pub struct ServerAccess {
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Passwort oder OAuth2-Zugriffstoken. Kommt vom `Tresor` der Plattform
    /// und wird hier nur durchgereicht, nie abgelegt.
    pub secret: String,
    pub tls_mode: TlsMode,
    /// Wie angemeldet wird. Entscheidet, wie `geheimnis` zu lesen ist.
    pub auth_method: AuthMethod,
    /// Wohin gesendet wird. Eigene Angabe, weil Postausgang und Posteingang
    /// bei fast jedem Anbieter auf verschiedenen Rechnern liegen
    /// (`imap.example.de` gegen `smtp.example.de`) — und bei manchen auf
    /// verschiedenen Ports desselben.
    pub send: Option<OutgoingServer>,
}

#[derive(Debug, Clone)]
pub struct OutgoingServer {
    pub host: String,
    pub port: u16,
    pub tls_mode: TlsMode,
}

/// Woher ein Backend sein Zugriffstoken bekommt, wenn `Anmeldeart::XOauth2`
/// gilt.
///
/// Ein festes Token im `Zugang` reicht nicht: Es läuft nach rund einer Stunde
/// ab, das Backend lebt aber so lange wie die App und meldet sich dabei immer
/// wieder neu an (Leerlauf, IDLE, Senden). Es fragt deshalb vor JEDER
/// Anmeldung hier nach; wer antwortet, erneuert bei Bedarf.
#[async_trait]
pub trait TokenSource: Send + Sync {
    /// Ein Token, das noch eine Weile gilt.
    async fn token(&self) -> Result<String>;

    /// Der Server hat `abgelehnt` nicht angenommen. Ein neues Token — oder
    /// `None`, wenn ein weiteres nichts ändern würde. Dann gilt die Ablehnung.
    async fn after_rejection(&self, rejected: &str) -> Result<Option<String>>;
}

/// Wie sich der Client ausweist.
///
/// Der Unterschied ist nicht bloss ein anderer Befehl: Bei `Passwort` steht
/// im Tresor ein Passwort, das jahrelang gilt. Bei `XOauth2` wird ein
/// **Zugriffstoken** gebraucht, das nach einer Stunde abläuft und erneuert
/// werden muss (siehe `Tokenquelle`) — wer das übersieht, baut einen Client,
/// der nach einer Stunde stumm aufhört zu arbeiten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthMethod {
    #[default]
    Password,
    /// SASL XOAUTH2. Das, was Gmail und Outlook verlangen — beide nehmen
    /// seit Jahren kein gewöhnliches Passwort mehr an.
    XOauth2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    /// Implizites TLS, Regelfall (993 / 465).
    Tls,
    /// Klartext mit anschließendem STARTTLS (143 / 587).
    Starttls,
}

#[derive(Debug, Clone)]
pub struct Folder {
    /// Die Kennung, unter der der Server den Ordner anspricht. Bei IMAP der
    /// Pfad, bei JMAP die Mailbox-Id — deshalb eine Zeichenkette und keine
    /// Struktur.
    pub path: String,
    /// Der anzuzeigende Name. Bei IMAP der letzte Pfadteil, bei JMAP der
    /// Name der Mailbox.
    pub name: String,
    pub delimiter: char,
    pub total: u32,
    pub unread: u32,
    /// Was der Server selbst über die Rolle sagt (SPECIAL-USE bei IMAP,
    /// `role` bei JMAP). Nicht aus dem Namen erraten: ein Ordner „Archiv"
    /// kann ein gewöhnlicher Ordner sein, und „[Gmail]/All Mail" ist keiner.
    pub role: Option<String>,
    /// IMAP-UIDVALIDITY. Ändert sie sich, ist jede gespeicherte UID dieses
    /// Ordners wertlos und der Ordner muss neu gelesen werden.
    pub uidvalidity: Option<u32>,
    pub highestmodseq: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Headers {
    /// Die Kennung der Nachricht beim Server.
    ///
    /// Zeichenkette und nicht Zahl: IMAP hat UIDs, JMAP hat `Email/id` —
    /// und eine erfundene Zahl fuer JMAP waere eine Luege, die erst beim
    /// zweiten Abgleich auffliegt.
    pub id: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    /// Der Anzeigename des Absenders, entschlüsselt. `None`, wenn er fehlt.
    pub from_name: Option<String>,
    /// Seine Adresse.
    pub from: String,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub sent_at: i64,
    pub size: u32,
    pub flags: Vec<Flag>,
}

/// Ein Empfänger. Der Name entschlüsselt, `None`, wenn er fehlt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flag {
    Seen,
    Flagged,
    Answered,
    Forwarded,
    Draft,
    Deleted,
    /// Alles, was der Server als eigenes Schlüsselwort führt.
    Keyword(String),
}

#[derive(Debug, Clone)]
pub struct Page {
    pub headers: Vec<Headers>,
    /// Marke für die nächste Seite — oder `None`, wenn der Ordner durch ist.
    pub next_cursor: Option<String>,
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
    pub sync_state: Option<SyncState>,
}

/// Woran ein Ordner sich beim nächsten Abgleich messen lässt.
///
/// Ohne ihn ist jeder Abgleich ein vollständiger Durchlauf — 200 Kopfzeilen,
/// auch wenn sich nichts getan hat. Jedes Feld ist optional, weil jedes
/// Protokoll nur einen Teil liefert: IMAP die Zähler, JMAP den `state`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncState {
    /// IMAP-UIDVALIDITY. Weicht sie ab, ist der ganze Stand wertlos.
    pub uidvalidity: Option<u32>,
    /// IMAP-UIDNEXT: Alles ab hier ist neu.
    pub uidnext: Option<u32>,
    /// IMAP-EXISTS: Wie viele Nachrichten der Ordner beim Server hatte.
    pub count: Option<u32>,
    /// IMAP-HIGHESTMODSEQ (CONDSTORE). Nur Server mit CONDSTORE liefern ihn.
    pub highestmodseq: Option<u64>,
    /// JMAP-`state` der Email-Objekte.
    pub state: Option<String>,
}

/// Ältere Nachrichten eines Ordners, die der Aufrufer noch nicht hat.
#[derive(Debug, Clone)]
pub struct Backfill {
    /// Neueste zuerst.
    pub headers: Vec<Headers>,
    /// Damit hat der Aufrufer alles: Dahinter fehlt nichts mehr.
    pub complete: bool,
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
pub fn missing_ids(
    descending: impl IntoIterator<Item = String>,
    known: &HashSet<String>,
    refetch: &HashSet<String>,
    count: u32,
) -> (Vec<String>, bool) {
    let mut missing: Vec<String> = descending
        .into_iter()
        .skip_while(|id| !known.contains(id))
        .filter(|id| !known.contains(id) || refetch.contains(id))
        .take(count as usize + 1)
        .collect();
    let all = missing.len() <= count as usize;
    missing.truncate(count as usize);
    (missing, all)
}

/// Kennungen eines Ordners, die älteste Mail zuerst.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdList {
    pub ids: Vec<String>,
    /// Zu welchem Bestand sie gehören (nur IMAP).
    pub uidvalidity: Option<u32>,
    /// Ab hier fragt `neue_kennungen` weiter. Bei IMAP die UID nach der
    /// höchsten GESEHENEN, nicht UIDNEXT: Mehr als gesehen ist nicht belegt.
    /// Bei JMAP der `state`. `None`: Der Server gibt keine her.
    pub cursor: Option<String>,
}

/// Was beim Holen einer bestimmten Mail herauskam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawLookup {
    Found(Vec<u8>),
    /// Der Ordner hat sie nicht mehr.
    Gone,
    /// Andere UIDVALIDITY: Die Kennung meint jetzt eine fremde Mail.
    UidValidityChanged,
}

/// SHA-256 als Hexzahl.
pub fn checksum(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Was sich in einem Ordner seit einem `Stand` getan hat.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    /// Nachrichten, die neu im Ordner sind — oder deren Kopfzeilen der
    /// Server ohnehin mitliefert (JMAP). Sie werden eingeordnet wie beim
    /// vollen Abgleich.
    pub headers: Vec<Headers>,
    /// Bekannte Nachrichten mit ihrem JETZIGEN Flaggenstand — vollständig,
    /// nicht als Unterschied. Ein Unterschied liesse sich nur gegen einen
    /// Stand rechnen, den die Warteschlange gerade verändert.
    pub flags: Vec<(String, Vec<Flag>)>,
    /// Kennungen, die der Ordner nicht mehr hat: gelöscht oder verschoben.
    pub removed: Vec<String>,
    /// Der Stand nach diesen Änderungen.
    pub sync_state: SyncState,
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("nicht erreichbar: {0}")]
    Unreachable(String),
    #[error("Anmeldung abgelehnt: {0}")]
    LoginRejected(String),
    #[error("Server antwortet unerwartet: {0}")]
    Unexpected(String),
    #[error("noch nicht gebaut: {0}")]
    NotImplemented(&'static str),
}

pub type Result<T> = std::result::Result<T, ProtocolError>;

/// Was eine `Klingel` nach dem Warten zu sagen hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// Der Server hat etwas gemeldet: neue Post, geänderte Flaggen,
    /// Verschwundenes. Was genau, sagt der nächste Abgleich — die Klingel
    /// läutet nur.
    Changed,
    /// Die Wartezeit ist um, ohne dass etwas kam. Die Verbindung steht noch;
    /// wer weiter warten will, ruft `warten` noch einmal (und erneuert damit
    /// bei IMAP das IDLE, bevor der Server es nach 30 Minuten verwirft).
    Quiet,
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
pub trait Notifier: Send {
    async fn wait(&mut self, at_most: std::time::Duration) -> Result<Notice>;
}

/// Wo eine Nachricht in ihrem Ordner liegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub id: String,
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
pub enum Lookup {
    /// Liegt dort, einmal oder öfter. Nie leer.
    Found(Vec<Location>),
    /// Der ganze Ordner ist befragt: Sie liegt nicht dort.
    Absent,
    /// Nicht gefunden, aber nicht der ganze Ordner befragt.
    Unclear,
}

impl Lookup {
    /// Aus den Fundorten einer Suche, die den ganzen Ordner erfasst hat.
    pub fn from_locations(locations: Vec<Location>) -> Self {
        if locations.is_empty() {
            Self::Absent
        } else {
            Self::Found(locations)
        }
    }

    /// Wo sie liegt; leer bei `NichtDa` und `Unklar`.
    pub fn locations(self) -> Vec<Location> {
        match self {
            Self::Found(locations) => locations,
            Self::Absent | Self::Unclear => Vec::new(),
        }
    }
}

/// Eine Nachricht, die die Suche beim Server gefunden hat, mit dem Ordner,
/// in dem sie liegt. Liegt dieselbe Email (JMAP) in zwei Mailboxen, sind das
/// zwei Funde — lokal sind es auch zwei Nachrichten.
#[derive(Debug, Clone)]
pub struct ServerHit {
    pub path: String,
    pub headers: Headers,
    /// Zu welchem Bestand die Kennung gehört (nur IMAP). Der Aufrufer legt
    /// den Fund nur ab, wenn sie zu seiner gemerkten passt.
    pub uidvalidity: Option<u32>,
}

/// Was eine Suche beim Server ergeben hat.
#[derive(Debug, Clone, Default)]
pub struct ServerSearch {
    pub hits: Vec<ServerHit>,
    /// Ordner, die den Suchbefehl abgelehnt haben (IMAP `NO`/`BAD`, etwa ein
    /// Ordner, den der Server gerade nicht öffnen mag, oder ein Zeichensatz,
    /// den er nicht kennt). Die übrigen sind trotzdem durchsucht.
    pub rejected: Vec<String>,
}

/// Was unter einer Notiz am Konto steht (`Kontobackend::kontonotiz`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountMetadata {
    /// Dieser Server kennt keine solchen Notizen.
    Unsupported,
    Empty,
    Value(String),
}

/// Was der Kern von einem Postfach braucht — und nicht mehr.
#[async_trait]
pub trait AccountBackend: Send + Sync {
    async fn folders(&self) -> Result<Vec<Folder>>;

    /// Kopfzeilen ab `ab_uid` absteigend, höchstens `anzahl`. Absteigend,
    /// weil jede Oberfläche mit der neuesten Nachricht anfängt.
    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page>;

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
    async fn changes(
        &self,
        _path: &str,
        _sync_state: &SyncState,
        _known: &[String],
    ) -> Result<Option<Changes>> {
        Ok(None)
    }

    /// Die neuesten Nachrichten des Ordners, die nicht in `bekannte` stehen,
    /// höchstens `anzahl` — zum Nachholen älterer Post. Was in `nochmal`
    /// steht, wird trotzdem geholt (siehe `was_fehlt`).
    ///
    /// Gefragt wird nach dem, was fehlt, und nicht ab einer Stelle: Der
    /// Bestand des Aufrufers kann Lücken haben.
    async fn backfill(
        &self,
        _path: &str,
        _known: &HashSet<String>,
        _refetch: &HashSet<String>,
        _count: u32,
    ) -> Result<Backfill> {
        Err(ProtocolError::NotImplemented("Ältere Mails nachholen"))
    }

    /// Alle Kennungen des Ordners. Anders als `kopfzeilen` nie nur ein
    /// Fenster, und eine Ablehnung ist ein Fehler, nie ein leerer Ordner: Wer
    /// danach entscheidet, was alt ist, hielte sonst alles für neu.
    async fn ids(&self, _path: &str) -> Result<IdList> {
        Err(ProtocolError::NotImplemented("Alle Kennungen"))
    }

    /// Was seit `marke` in den Ordner gekommen ist, auch Hineinverschobenes.
    /// Darf Bekanntes noch einmal nennen. `None`: Das lässt sich von dort aus
    /// nicht sagen, dann hilft nur `kennungen`.
    async fn new_ids(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        _cursor: &str,
    ) -> Result<Option<IdList>> {
        Ok(None)
    }

    /// Die Kopfzeilen bestimmter Nachrichten, in beliebiger Reihenfolge. Was
    /// es nicht mehr gibt, fehlt. `None`: Der Ordner hat einen anderen
    /// Bestand als `uidvalidity`.
    async fn headers_of(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        _ids: &[String],
    ) -> Result<Option<Vec<Headers>>> {
        Err(ProtocolError::NotImplemented("Kopfzeilen nach Kennung"))
    }

    /// Wie `rohfassung`, aber nur, wenn die Nachricht noch dort liegt.
    async fn raw_message_at(&self, _path: &str, _location: &Location) -> Result<RawLookup> {
        Err(ProtocolError::NotImplemented("Rohfassung am Fundort"))
    }

    /// Welche dieser Nachrichten einen Anhang haben (Regel: `anhang`), ohne
    /// ihren Inhalt zu holen. Worüber der Server nichts sagt, fehlt in der
    /// Antwort; die Vorgabe sagt über nichts etwas.
    async fn has_attachments(&self, _path: &str, _ids: &[String]) -> Result<Vec<(String, bool)>> {
        Ok(Vec::new())
    }

    /// Eine Klingel für den Ordner `pfad` — oder `None`, wenn der Server
    /// nichts von sich aus meldet (kein IDLE, keine `eventSourceUrl`). Dann
    /// bleibt dem Aufrufer nur, im Takt zu fragen; die Vorgabe sagt genau
    /// das. Bei JMAP gilt sie für das ganze Konto, `pfad` ist dort ohne
    /// Belang.
    async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
        Ok(None)
    }

    /// Die vollständige Nachricht als RFC-5322-Rohfassung. Geparst wird
    /// einmal, im Kern, mit `mail-parser` — nicht zweimal verschieden.
    async fn raw_message(&self, path: &str, id: &str) -> Result<Vec<u8>>;

    async fn set_flags(&self, path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()>;

    async fn move_message(&self, from: &str, id: &str, destination: &str) -> Result<()>;

    /// Eine Nachricht in einen Ordner legen (IMAP APPEND).
    ///
    /// `empfangen_am` MUSS mitgegeben werden: Ohne internaldate setzt der
    /// Server den Zeitpunkt des Einlegens, und jede kopierte Nachricht trägt
    /// dann das Datum des Umzugstags statt ihres eigenen.
    ///
    /// Gibt KEINE Kennung zurück: Ohne die Erweiterung UIDPLUS verrät der
    /// Server die UID der eingelegten Nachricht nicht, und eine erfundene
    /// wäre schlimmer als keine.
    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()>;

    /// Wie `anhaengen`, und sagt, wo die Nachricht jetzt liegt. Für
    /// Entwürfe: Deren nächste Fassung muss die vorige wieder wegräumen.
    ///
    /// `message_id` (ohne spitze Klammern) muss je Aufruf einmalig sein und in
    /// `roh` stehen; darüber wird sie wiedergefunden. `None` heisst: Sie
    /// liegt dort, aber der Server verrät nicht wo. Das ist kein Fehler —
    /// wer es dafür hielte, legte sie ein zweites Mal ein.
    async fn append_and_locate(
        &self,
        path: &str,
        raw: &[u8],
        received_at: i64,
        flags: &[Flag],
        message_id: &str,
    ) -> Result<Option<Location>> {
        self.append(path, raw, received_at, flags).await?;
        Ok(self
            .find_by_message_id(path, message_id)
            .await
            .map(Lookup::locations)
            .unwrap_or_default()
            .into_iter()
            .next())
    }

    /// Alle Nachrichten des Ordners mit genau dieser Message-Id (ohne
    /// spitze Klammern). `Unklar`, wenn der Server nicht den ganzen Ordner
    /// befragen liess.
    async fn find_by_message_id(&self, path: &str, message_id: &str) -> Result<Lookup>;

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
    async fn delete_permanently(&self, path: &str, location: &Location) -> Result<bool>;

    /// Legt den Entwürfe-Ordner an und gibt seine Kennung zurück. Nur rufen,
    /// wenn der Server keinen hat.
    async fn create_drafts_folder(&self) -> Result<String>;

    /// Legt den Gesendet-Ordner an und gibt seine Kennung zurück. Nur rufen,
    /// wenn der Server keinen hat. Ohne ihn liegt keine Kopie des Gesendeten
    /// beim Server — und nach einem Absturz beim Senden lässt sich nicht
    /// mehr feststellen, ob die Mail draussen ist (Bug #1851).
    async fn create_sent_folder(&self) -> Result<String> {
        Err(ProtocolError::NotImplemented("Gesendet-Ordner anlegen"))
    }

    /// Legt einen gewöhnlichen Ordner auf oberster Ebene an (ohne Rolle) und
    /// gibt seine Kennung zurück — bei IMAP den Pfad, bei JMAP die Id. Gibt
    /// es ihn schon, ist das kein Fehler. Nur ASCII-Namen: Für alles andere
    /// bräuchte IMAP modifiziertes UTF-7.
    async fn ensure_folder(&self, _name: &str) -> Result<String> {
        Err(ProtocolError::NotImplemented("Ordner anlegen"))
    }

    /// Behält der Ordner eigene Schlüsselwörter wie `$schlummer-…`? Bei IMAP
    /// nur, wenn PERMANENTFLAGS `\*` enthält — Exchange etwa lässt das
    /// meist nicht zu. Ohne Antwort: nein. Wer nicht weiß, ob ein Wort
    /// hält, verlässt sich nicht darauf.
    async fn supports_own_keywords(&self, _path: &str) -> Result<bool> {
        Ok(false)
    }

    /// Eine kleine Notiz am Konto, die jedes Gerät sieht, aber kein
    /// Mailprogramm zeigt (IMAP METADATA, RFC 5464, privater Eintrag). Ein
    /// Fehler heißt nie „leer“.
    ///
    /// Die Vorgabe „kann nicht“ gilt auch für JMAP: Die Entsprechung dort
    /// (`urn:ietf:params:jmap:metadata`) ist noch ein Entwurf.
    async fn account_metadata(&self, _key: &str) -> Result<AccountMetadata> {
        Ok(AccountMetadata::Unsupported)
    }

    /// Schreibt die Notiz, `None` löscht sie. Es gibt keine Bedingung wie
    /// „nur, wenn leer“: Wer zuletzt schreibt, dessen Wert steht da.
    /// `false`: Der Server kann es nicht, geschrieben ist nichts. `wert`
    /// darf nur druckbares ASCII ohne `"` und `\` enthalten.
    async fn set_account_metadata(&self, _key: &str, _value: Option<&str>) -> Result<bool> {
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
    async fn search(&self, _paths: &[String], _query: &str, _count: u32) -> Result<ServerSearch> {
        Err(ProtocolError::NotImplemented("Suche auf dem Server"))
    }

    /// Verschickt eine fertige Nachricht.
    ///
    /// `absender` ist der Umschlag-Absender (SMTP `MAIL FROM`), nicht die
    /// `From:`-Kopfzeile. Die beiden dürfen auseinandergehen — bei
    /// Verteilern und Weiterleitungen tun sie das regelmässig — und ein
    /// Server, der prüft, prüft den Umschlag.
    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()>;

    /// Anmelden, ohne etwas zu verändern — für „Verbindung prüfen". Prüft
    /// beide Richtungen: Ein Konto, das liest, aber nicht senden kann, fällt
    /// sonst erst beim ersten Absenden auf, mit einer fertig geschriebenen
    /// Mail in der Hand.
    async fn check_connection(&self) -> Result<()> {
        self.folders().await.map(|_| ())
    }
}
