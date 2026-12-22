//! Der Zugang zu nanohive, wie ihn die Apps brauchen: Vorschläge der Agenten
//! lesen, zum Anzeigen aufbereiten und ablehnen.
//!
//! nanohive läuft auf demselben Rechner wie RustyMail. Diese Kiste spricht
//! seine Schnittstelle für Apps (`spec/openapi.json`), nicht die für Kanäle;
//! die spricht `rustymail-kanal`.
//!
//! **Freigeben kann sie nicht**, und das ist Absicht: Dafür verlangt nanohive
//! künftig einen Beweis, dass ein Mensch am Gerät sitzt.
//!
//! Der Schlüssel ist hier ein Parameter ([`Schluessel`]). nanohive legt ihn an;
//! wo er liegt, ist Sache der Plattform (Desktop: der Schlüsselbund).

pub mod anzeige;
pub mod deutsch;
#[cfg(feature = "attrappe")]
pub mod attrappe;
#[cfg(feature = "attrappe")]
mod vertrag;
mod vorschlag;
mod zugang;

pub use vorschlag::{Bezug, Feld, OhneAntwort, Vorschlag};
pub use zugang::{Client, Ort, Schluessel, Zugang, Zugangsfehler};
