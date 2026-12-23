//! Die ViewModels — das, was über die Grenze nach draußen geht.
//!
//! Grobkörnig mit Absicht. Ein Kern, der `betreff(id)` und `absender(id)`
//! einzeln anbietet, wird von der Oberfläche pro Zeile dreimal gerufen; bei
//! 200 Zeilen sind das 600 Grenzübertritte für einen Bildschirm. Hier geht
//! stattdessen die fertige Zeile raus.
//!
//! Zeitpunkte sind Unix-Millisekunden (`i64`), keine Datumstypen: Swift und
//! Kotlin haben eigene, und eine Zeitzone, die über die Grenze wandert, ist
//! eine Fehlerquelle ohne Gegenwert.

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AccountInfo {
    pub id: String,
    pub label: String,
    pub address: String,
    /// Der Name im „Von" ausgehender Mails, falls gesetzt.
    pub sender_name: Option<String>,
    pub health: Health,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Health {
    Good,
    /// Erreichbar, aber mit Vorbehalt — etwa ein Token, das bald abläuft.
    Degraded {
        reason: String,
    },
    Broken {
        reason: String,
    },
    /// Der Zugriff ist widerrufen oder verfallen (nur bei Anmeldung im
    /// Browser). Warten hilft nicht: Die Oberfläche bietet „Neu anmelden" an.
    LoginRequired {
        reason: String,
    },
    /// Noch nie verbunden.
    Unknown,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FolderInfo {
    pub id: String,
    pub path: String,
    pub label: String,
    /// Posteingang, Gesendet, Papierkorb … — die Oberfläche soll Systemordner
    /// nicht an deutschen Namen erraten müssen.
    pub role: FolderRole,
    pub total: u32,
    pub unread: u32,
    /// Was der Server selbst über die Rolle sagt (SPECIAL-USE ohne
    /// Rückstrich, JMAP `role`), roh — auch Rollen, die `rolle` nicht
    /// kennt. Gmail hat kein Archiv, nur „Alle Nachrichten" (`all`): Dorthin
    /// archiviert der Kern, und eine Oberfläche muss das sehen können
    /// (`ordner_fuer_rolle`). `None`: Der Server nennt keine.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub server_role: Option<String>,
    /// The `id` of the folder this one sits in — always one in the same
    /// list, the nearest listed ancestor if the direct parent is missing
    /// (IMAP lists no `\Noselect` folder). `None` on the top level. From
    /// JMAP `parentId`, for IMAP from path and delimiter.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FolderRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Spam,
    Archive,
    /// Der Ordner „Schlummern", den diese App für geschlummerte Gespräche
    /// anlegt. Keine Rolle des Servers — erkannt am Namen.
    Snoozed,
    Other,
}

/// Wie ein Ordner in der Oberfläche heißt. Systemordner heißen bei jedem
/// Anbieter anders („INBOX“, „Sent Items“, „Gesendete Objekte“,
/// „[Gmail]/Sent Mail“); die App nennt sie einheitlich nach ihrer Rolle.
/// Nur eigene Ordner behalten ihre Beschriftung.
///
/// Im Kern, damit Desktop, Android und iOS dieselben Namen zeigen.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn folder_display_name(role: FolderRole, label: String) -> String {
    match role {
        FolderRole::Inbox => "Posteingang",
        FolderRole::Drafts => "Entwürfe",
        FolderRole::Sent => "Gesendet",
        FolderRole::Archive => "Archiv",
        FolderRole::Spam => "Spam",
        FolderRole::Trash => "Papierkorb",
        FolderRole::Snoozed => "Schlummern",
        FolderRole::Other => return label,
    }
    .to_owned()
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadSummary {
    pub thread_id: String,
    pub subject: String,
    /// Mit wem das Gespräch geführt wird, fertig zum Anzeigen: Namen, sonst
    /// Adressen, der letzte zuerst und nie man selbst. Wo man der Absender
    /// ist, eine Angabe „An: …“.
    pub participants: Vec<String>,
    pub preview: String,
    pub last_message_at: i64,
    pub count: u32,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    /// Bis wann geschlummert, falls geschlummert.
    pub snoozed_until: Option<i64>,
    /// Der Kreis vor der Zeile: mit wem das Gespräch geführt wird. `None`,
    /// solange das nicht bekannt ist — die Oberfläche zeigt dann einen Kreis
    /// ohne Initialen, damit die Zeilen untereinander anfangen.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub sender_avatar: Option<crate::sender_avatar::SenderAvatar>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MessageInfo {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub sent_at: i64,
    /// Noch nicht gelesen — je Nachricht, nicht je Gespräch: Kommt in ein
    /// offenes Gespräch eine neue, ist nur sie es.
    pub unread: bool,
    /// Der Textkörper, bereits aufbereitet: Inline-Bilder sind durch
    /// `cid:`-Ersetzung auf lokale Kennungen umgeschrieben, nicht auf
    /// Fremdadressen. Was nach aussen zeigt, zeigt nach aussen erst, wenn
    /// die Person es erlaubt.
    pub body: Body,
    pub attachments: Vec<AttachmentInfo>,
    /// Vom Konto selbst geschickt — eine eigene Antwort aus „Gesendet“
    /// oder eine Kopie an sich selbst.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub from_me: bool,
    /// Die Kennung (`id`) der Nachricht im selben Gespräch, auf die diese
    /// antwortet (In-Reply-To). `None`, wenn sie dort nicht steht oder der
    /// Kopf fehlt.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub reply_to_id: Option<String>,
    /// Was sich einklappen lässt, ohne etwas zu verschweigen — siehe
    /// `faden.rs`. `None`, solange niemand gefaltet hat.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub quote_fold: Option<crate::thread::QuoteFold>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Address {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Body {
    /// Reiner Text. Immer vorhanden, notfalls aus dem HTML gewonnen.
    Text { content: String },
    /// Ein zerlegtes HTML-Dokument: eine flache Folge von Blöcken, die
    /// jede Plattform mit ihren eigenen Mitteln zeichnet. Kein HTML mehr,
    /// keine WebView — siehe `dokument.rs`.
    Html {
        document: crate::document::MailDocument,
        /// Reiner Text derselben Nachricht, für Vorschau und Suche.
        text_fallback: String,
        /// Das **bereinigte** HTML für die Originalansicht (so, wie der
        /// Absender die Mail gemeint hat). Ohne Skripte, Ereignis-Attribute,
        /// Formulare und eingebettete Rahmen; fremde Adressen stehen noch
        /// darin, geladen werden sie erst, wenn die Person es erlaubt — das
        /// entscheidet die Oberfläche, nicht dieses Feld.
        html: String,
    },
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AttachmentInfo {
    pub id: String,
    pub file_name: String,
    pub media_type: String,
    pub size: u64,
    /// Inline-Bilder stehen im Textkörper und gehören nicht in die
    /// Anhangsliste darunter.
    pub inline: bool,
    /// Die Content-Id, auf die der Textkörper per `cid:` verweist.
    pub content_id: Option<String>,
}

impl MessageInfo {
    /// Der darstellbare Text, egal welcher Teil vorliegt.
    ///
    /// Steht hier und nicht in der Oberfläche: Sonst baut jede der drei
    /// Plattformen die Fallunterscheidung nach, und eine davon vergisst den
    /// HTML-Fall — bei Newslettern bliebe die Anzeige dort leer.
    pub fn body_text(&self) -> String {
        match &self.body {
            Body::Text { content } => content.clone(),
            Body::Html { text_fallback, .. } => text_fallback.clone(),
        }
    }
}

/// Eine Seite Gesprächszeilen samt Marke für die nächste. Keine Seitenzahlen:
/// IMAP-Ordner verändern sich unter der Hand, eine Marke überlebt das.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadPage {
    pub rows: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
    /// Beim Server können ältere Mails liegen, die nicht auf diesem Gerät
    /// sind. „Älteste zuerst“ und jeder Filter kennen sie nicht — die
    /// Oberfläche sagt das dazu.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub older_at_server: bool,
}

/// Ein Stück Text, hervorgehoben oder nicht. Eine Zeile mit Treffern ist
/// eine Folge solcher Stücke — keine Zeichenpositionen, weil Rust, Swift und
/// Kotlin Zeichen verschieden zählen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextPiece {
    pub text: String,
    pub highlighted: bool,
}

/// Ein Gespräch, das die Suche gefunden hat, in dem Ordner, in dem es liegt.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchHit {
    /// Damit wird das Gespräch geöffnet (`Kern::gespraech`).
    pub folder_id: String,
    /// Für den Ordner-Hinweis an der Zeile. Die Beschriftung kennt die
    /// Oberfläche aus ihrer Ordnerliste.
    pub folder_path: String,
    /// Die Zeile wie in der Gesprächsliste; `betreff` ist der Betreff der
    /// neuesten PASSENDEN Nachricht, `vorschau` der Ausschnitt als Text.
    pub row: ThreadSummary,
    /// Derselbe Betreff mit Hervorhebung.
    pub subject: Vec<TextPiece>,
    /// Ein Ausschnitt des Textes um den ersten Treffer, mit Hervorhebung.
    /// Leer, solange der Körper der Nachricht nicht geholt ist.
    pub snippet: Vec<TextPiece>,
}

/// Das Ergebnis einer Suche.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchResult {
    /// Die Eingabe, auf die das hier antwortet. Eine Oberfläche, die bei
    /// jedem Tastendruck sucht, bekommt Antworten in beliebiger Reihenfolge
    /// zurück und verwirft die, die nicht mehr zur Eingabe passen.
    pub query: String,
    pub hits: Vec<SearchHit>,
    /// Nur der eigene Bestand ist durchsucht (`Kern::suchen`). Mails, die
    /// nie abgeglichen wurden, fehlen; die findet `Kern::suchen_auf_server`,
    /// und dessen Ergebnis trägt hier `false`.
    pub local_only: bool,
    /// Ordner (Kennungen wie in der Ordnerliste), in denen die Suche beim
    /// Server nicht ging — der Server hat abgelehnt, oder der Ordner muss
    /// erst abgeglichen werden. Leer bei der lokalen Suche.
    pub not_searched_folders: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_are_named_by_role_own_ones_by_label() {
        assert_eq!(
            folder_display_name(FolderRole::Inbox, "INBOX".into()),
            "Posteingang"
        );
        assert_eq!(
            folder_display_name(FolderRole::Sent, "[Gmail]/Sent Mail".into()),
            "Gesendet"
        );
        assert_eq!(
            folder_display_name(FolderRole::Drafts, "Drafts".into()),
            "Entwürfe"
        );
        assert_eq!(
            folder_display_name(FolderRole::Trash, "Trash".into()),
            "Papierkorb"
        );
        assert_eq!(
            folder_display_name(FolderRole::Other, "Rechnungen 2026".into()),
            "Rechnungen 2026"
        );
    }
}
