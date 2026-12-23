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
pub struct KontoAnsicht {
    pub id: String,
    pub beschriftung: String,
    pub adresse: String,
    /// Der Name im „Von" ausgehender Mails, falls gesetzt.
    pub absendername: Option<String>,
    pub gesundheit: Gesundheit,
    pub ungelesen: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Gesundheit {
    Gut,
    /// Erreichbar, aber mit Vorbehalt — etwa ein Token, das bald abläuft.
    Wacklig {
        grund: String,
    },
    Kaputt {
        grund: String,
    },
    /// Der Zugriff ist widerrufen oder verfallen (nur bei Anmeldung im
    /// Browser). Warten hilft nicht: Die Oberfläche bietet „Neu anmelden" an.
    AnmeldungNoetig {
        grund: String,
    },
    /// Noch nie verbunden.
    Unbekannt,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct OrdnerAnsicht {
    pub id: String,
    pub pfad: String,
    pub beschriftung: String,
    /// Posteingang, Gesendet, Papierkorb … — die Oberfläche soll Systemordner
    /// nicht an deutschen Namen erraten müssen.
    pub rolle: Ordnerrolle,
    pub gesamt: u32,
    pub ungelesen: u32,
    /// Was der Server selbst über die Rolle sagt (SPECIAL-USE ohne
    /// Rückstrich, JMAP `role`), roh — auch Rollen, die `rolle` nicht
    /// kennt. Gmail hat kein Archiv, nur „Alle Nachrichten" (`all`): Dorthin
    /// archiviert der Kern, und eine Oberfläche muss das sehen können
    /// (`ordner_fuer_rolle`). `None`: Der Server nennt keine.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub serverrolle: Option<String>,
    /// The `id` of the folder this one sits in — always one in the same
    /// list, the nearest listed ancestor if the direct parent is missing
    /// (IMAP lists no `\Noselect` folder). `None` on the top level. From
    /// JMAP `parentId`, for IMAP from path and delimiter.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Ordnerrolle {
    Eingang,
    Gesendet,
    Entwuerfe,
    Papierkorb,
    Spam,
    Archiv,
    /// Der Ordner „Schlummern", den diese App für geschlummerte Gespräche
    /// anlegt. Keine Rolle des Servers — erkannt am Namen.
    Schlummern,
    Sonstiger,
}

/// Wie ein Ordner in der Oberfläche heißt. Systemordner heißen bei jedem
/// Anbieter anders („INBOX“, „Sent Items“, „Gesendete Objekte“,
/// „[Gmail]/Sent Mail“); die App nennt sie einheitlich nach ihrer Rolle.
/// Nur eigene Ordner behalten ihre Beschriftung.
///
/// Im Kern, damit Desktop, Android und iOS dieselben Namen zeigen.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn ordner_anzeigename(rolle: Ordnerrolle, beschriftung: String) -> String {
    match rolle {
        Ordnerrolle::Eingang => "Posteingang",
        Ordnerrolle::Entwuerfe => "Entwürfe",
        Ordnerrolle::Gesendet => "Gesendet",
        Ordnerrolle::Archiv => "Archiv",
        Ordnerrolle::Spam => "Spam",
        Ordnerrolle::Papierkorb => "Papierkorb",
        Ordnerrolle::Schlummern => "Schlummern",
        Ordnerrolle::Sonstiger => return beschriftung,
    }
    .to_owned()
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadZeile {
    pub thread_id: String,
    pub betreff: String,
    /// Mit wem das Gespräch geführt wird, fertig zum Anzeigen: Namen, sonst
    /// Adressen, der letzte zuerst und nie man selbst. Wo man der Absender
    /// ist, eine Angabe „An: …“.
    pub beteiligte: Vec<String>,
    pub vorschau: String,
    pub letzte_nachricht_am: i64,
    pub anzahl: u32,
    pub ungelesen: bool,
    pub markiert: bool,
    pub hat_anhang: bool,
    /// Bis wann geschlummert, falls geschlummert.
    pub schlummert_bis: Option<i64>,
    /// Der Kreis vor der Zeile: mit wem das Gespräch geführt wird. `None`,
    /// solange das nicht bekannt ist — die Oberfläche zeigt dann einen Kreis
    /// ohne Initialen, damit die Zeilen untereinander anfangen.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub absenderbild: Option<crate::absenderbild::Absenderbild>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NachrichtAnsicht {
    pub id: String,
    pub thread_id: String,
    pub betreff: String,
    pub von: Adresse,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
    pub blindkopie: Vec<Adresse>,
    pub gesendet_am: i64,
    /// Noch nicht gelesen — je Nachricht, nicht je Gespräch: Kommt in ein
    /// offenes Gespräch eine neue, ist nur sie es.
    pub ungelesen: bool,
    /// Der Textkörper, bereits aufbereitet: Inline-Bilder sind durch
    /// `cid:`-Ersetzung auf lokale Kennungen umgeschrieben, nicht auf
    /// Fremdadressen. Was nach aussen zeigt, zeigt nach aussen erst, wenn
    /// die Person es erlaubt.
    pub koerper: Koerper,
    pub anhaenge: Vec<AnhangAnsicht>,
    /// Vom Konto selbst geschickt — eine eigene Antwort aus „Gesendet“
    /// oder eine Kopie an sich selbst.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub von_mir: bool,
    /// Die Kennung (`id`) der Nachricht im selben Gespräch, auf die diese
    /// antwortet (In-Reply-To). `None`, wenn sie dort nicht steht oder der
    /// Kopf fehlt.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub antwort_auf: Option<String>,
    /// Was sich einklappen lässt, ohne etwas zu verschweigen — siehe
    /// `faden.rs`. `None`, solange niemand gefaltet hat.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub faltung: Option<crate::faden::Faltung>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Adresse {
    pub name: Option<String>,
    pub adresse: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Koerper {
    /// Reiner Text. Immer vorhanden, notfalls aus dem HTML gewonnen.
    Text { inhalt: String },
    /// Ein zerlegtes HTML-Dokument: eine flache Folge von Blöcken, die
    /// jede Plattform mit ihren eigenen Mitteln zeichnet. Kein HTML mehr,
    /// keine WebView — siehe `dokument.rs`.
    Html {
        dokument: crate::dokument::Dokument,
        /// Reiner Text derselben Nachricht, für Vorschau und Suche.
        text_ersatz: String,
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
pub struct AnhangAnsicht {
    pub id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub groesse: u64,
    /// Inline-Bilder stehen im Textkörper und gehören nicht in die
    /// Anhangsliste darunter.
    pub inline: bool,
    /// Die Content-Id, auf die der Textkörper per `cid:` verweist.
    pub content_id: Option<String>,
}

impl NachrichtAnsicht {
    /// Der darstellbare Text, egal welcher Teil vorliegt.
    ///
    /// Steht hier und nicht in der Oberfläche: Sonst baut jede der drei
    /// Plattformen die Fallunterscheidung nach, und eine davon vergisst den
    /// HTML-Fall — bei Newslettern bliebe die Anzeige dort leer.
    pub fn koerper_text(&self) -> String {
        match &self.koerper {
            Koerper::Text { inhalt } => inhalt.clone(),
            Koerper::Html { text_ersatz, .. } => text_ersatz.clone(),
        }
    }
}

/// Eine Seite Gesprächszeilen samt Marke für die nächste. Keine Seitenzahlen:
/// IMAP-Ordner verändern sich unter der Hand, eine Marke überlebt das.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadSeite {
    pub zeilen: Vec<ThreadZeile>,
    pub weitere_marke: Option<String>,
    /// Beim Server können ältere Mails liegen, die nicht auf diesem Gerät
    /// sind. „Älteste zuerst“ und jeder Filter kennen sie nicht — die
    /// Oberfläche sagt das dazu.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub aeltere_beim_server: bool,
}

/// Ein Stück Text, hervorgehoben oder nicht. Eine Zeile mit Treffern ist
/// eine Folge solcher Stücke — keine Zeichenpositionen, weil Rust, Swift und
/// Kotlin Zeichen verschieden zählen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Textstueck {
    pub text: String,
    pub hervorgehoben: bool,
}

/// Ein Gespräch, das die Suche gefunden hat, in dem Ordner, in dem es liegt.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Suchtreffer {
    /// Damit wird das Gespräch geöffnet (`Kern::gespraech`).
    pub ordner_id: String,
    /// Für den Ordner-Hinweis an der Zeile. Die Beschriftung kennt die
    /// Oberfläche aus ihrer Ordnerliste.
    pub ordner_pfad: String,
    /// Die Zeile wie in der Gesprächsliste; `betreff` ist der Betreff der
    /// neuesten PASSENDEN Nachricht, `vorschau` der Ausschnitt als Text.
    pub zeile: ThreadZeile,
    /// Derselbe Betreff mit Hervorhebung.
    pub betreff: Vec<Textstueck>,
    /// Ein Ausschnitt des Textes um den ersten Treffer, mit Hervorhebung.
    /// Leer, solange der Körper der Nachricht nicht geholt ist.
    pub ausschnitt: Vec<Textstueck>,
}

/// Das Ergebnis einer Suche.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Suchergebnis {
    /// Die Eingabe, auf die das hier antwortet. Eine Oberfläche, die bei
    /// jedem Tastendruck sucht, bekommt Antworten in beliebiger Reihenfolge
    /// zurück und verwirft die, die nicht mehr zur Eingabe passen.
    pub abfrage: String,
    pub treffer: Vec<Suchtreffer>,
    /// Nur der eigene Bestand ist durchsucht (`Kern::suchen`). Mails, die
    /// nie abgeglichen wurden, fehlen; die findet `Kern::suchen_auf_server`,
    /// und dessen Ergebnis trägt hier `false`.
    pub nur_lokal: bool,
    /// Ordner (Kennungen wie in der Ordnerliste), in denen die Suche beim
    /// Server nicht ging — der Server hat abgelehnt, oder der Ordner muss
    /// erst abgeglichen werden. Leer bei der lokalen Suche.
    pub nicht_durchsucht: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemordner_heissen_nach_ihrer_rolle_eigene_nach_ihrer_beschriftung() {
        assert_eq!(ordner_anzeigename(Ordnerrolle::Eingang, "INBOX".into()), "Posteingang");
        assert_eq!(
            ordner_anzeigename(Ordnerrolle::Gesendet, "[Gmail]/Sent Mail".into()),
            "Gesendet"
        );
        assert_eq!(ordner_anzeigename(Ordnerrolle::Entwuerfe, "Drafts".into()), "Entwürfe");
        assert_eq!(ordner_anzeigename(Ordnerrolle::Papierkorb, "Trash".into()), "Papierkorb");
        assert_eq!(
            ordner_anzeigename(Ordnerrolle::Sonstiger, "Rechnungen 2026".into()),
            "Rechnungen 2026"
        );
    }
}
