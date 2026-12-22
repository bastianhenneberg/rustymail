//! Was der Postfachassistent bekommt und was er zurückgibt.
//!
//! Eine Mail (genauer: ein Gespräch) geht hinein, ein [`Vorschlag`] in einer
//! festen Form kommt heraus. Diese Kiste kennt **kein** Modell und keinen
//! Anbieter: Sie baut die Anweisungen ([`anfrage`]), beschreibt die verlangte
//! Form als JSON-Schema ([`schema`]) und prüft jede Antwort ([`pruefen`]),
//! gleich woher sie kommt — Anthropic, ein lokales Ollama oder später ein
//! nanohive-Server. Wie eine Quelle das Schema dem Modell gibt, ist ihre
//! Sache.
//!
//! Ohne Netz, ohne Kern, ohne Datenbank: nanohive soll sie beziehen können
//! wie heute `mail-abholer`.
//!
//! Was eine Mail dem Modell nicht befehlen kann: Es gibt keine Werkzeuge und
//! keine Empfänger in der Form. Ein Ordner gilt nur, wenn er in der
//! mitgegebenen Liste steht. Eine eingeschleuste Anweisung erzeugt höchstens
//! einen schlechten Vorschlag, und den sieht ein Mensch.

mod anfrage;
mod form;
mod pruefung;
mod schema;

pub use anfrage::{Anfrage, MAILTEXT_HOECHSTENS, anfrage};
pub use form::{Aufgabe, Auftrag, Auftragsart, Mailinhalt, Nachricht, Termin, Vorschlag};
pub use pruefung::{
    ANTWORT_HOECHSTENS_BYTES, Formfehler, ZUSAMMENFASSUNG_HOECHSTENS, bereinigen, pruefen,
};
pub use schema::schema;
