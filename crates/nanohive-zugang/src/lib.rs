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
//! **Offen: Woher die App ihren Schlüssel bekommt.** Er ist hier ein
//! Parameter ([`Schluessel`]). Wer ihn anlegt und wo er liegt, ist noch nicht
//! entschieden.

pub mod anzeige;
#[cfg(feature = "attrappe")]
pub mod attrappe;
#[cfg(feature = "attrappe")]
mod vertrag;
mod vorschlag;
mod zugang;

pub use vorschlag::{Bezug, Feld, OhneAntwort, Vorschlag};
pub use zugang::{Client, Ort, Schluessel, Zugang, Zugangsfehler};
