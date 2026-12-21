//! `rustymail-kanal`: der Kanal-Adapter zwischen RustyMail und nanohive.
//!
//! Ein Dienst ohne Fenster. Er reicht neue Mails eingeschalteter Konten an
//! nanohive auf demselben Rechner weiter und legt freigegebene Antworten als
//! Entwurf beim Mailserver ab. Er sendet nie.
//!
//! nanohive beschreibt die Gegenseite in `docs/build-a-channel.md` und
//! `spec/channel/openapi.json`. Zwei Sätze daraus tragen den ganzen Aufbau:
//! **nichts verlieren** ([`ablage`] schreibt auf, bevor etwas hinausgeht, und
//! hakt erst nach der Zusage ab) und **nichts zweimal tun** ([`aktionen`]).
//!
//! Nur unter Unix: nanohive ist über einen Unix-Socket zu erreichen.
#![cfg(unix)]

pub mod abholer;
pub mod ablage;
pub mod aktionen;
pub mod befehle;
pub mod dienst;
pub mod kontodatei;
pub mod nanohive;
pub mod post;
pub mod postfach;
pub mod tresor;
pub mod wache;
