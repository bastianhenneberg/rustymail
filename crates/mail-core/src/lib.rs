//! Der Kern des Mail-Clients: alles außer der Darstellung.
//!
//! Drei Oberflächen hängen daran — die Desktop-App (linkt diese Kiste
//! direkt), SwiftUI auf iOS und Compose auf Android (über `bindings/mail-ffi`).
//! Was hier liegt, muss auf allen drei gleich sein; was sich pro Plattform
//! unterscheidet, gehört in eine Hülle: Zugangsdaten (`Tresor`), die
//! Darstellung des Textkörpers, Benachrichtigungen, Dateiauswahl.
//!
//! Diese App steht für sich. Sie hat nichts mit `peppermint/mailbox` zu tun —
//! das Paket bleibt, wo es ist, und bedient die Online-Produkte weiter. Hier
//! gibt es keine Mitte, keine Zuweisung und keine Werkzeugleiste aus einem
//! fremden System. Vorschläge und Gespräche aus nanohive zeigt die App nur an;
//! KI steckt keine darin.
//!
//! Diese Kiste baut ohne NDK, ohne Xcode und ohne JVM. Das ist Absicht und
//! soll so bleiben: Es ist der Unterschied zwischen „ich kann die Logik
//! prüfen" und „ich erfahre nach 15 Minuten Cloud-Build, ob sie stimmt".

mod abgleich;
mod absenderbild;
pub mod anhang;
mod anhangbefund;
pub mod anmeldung;
pub mod ansicht;
pub mod assistent;
pub mod antwort;
mod beobachter;
pub mod dokument;
pub mod bilderfreigabe;
pub mod entwurf;
pub mod ereignis;
pub mod faden;
pub mod fehler;
mod gegenueber;
pub mod kern;
pub mod koerper;
pub mod konto;
mod nachholen;
mod neue_post;
pub mod registrierung;
pub mod rueckweg;
pub mod schlummern;
pub mod schreiben;
pub mod schreibdokument;
pub mod signatur;
mod sortierung;
pub mod suche;
pub mod tresor;
mod versand;
pub mod vorschlaege;
pub mod ziehen;

pub use absenderbild::Absenderbild;
pub use anhang::Anhanginhalt;
pub use anmeldung::{Angemeldet, Browseranmeldung};
pub use ansicht::*;
pub use assistent::{
    Assistentauftrag, Assistentfehler, Assistentlage, Assistentquelle, Assistentstand,
    Ollamaangabe, Ordnervorschlag,
};
pub use antwort::Antwortauftrag;
pub use beobachter::Beobachtung;
pub use bilderfreigabe::{Bilderfreigabe, Bilderstand};
pub use entwurf::{Entwurf, Entwurfsinhalt};
pub use ereignis::{Ereignis, EreignisHoerer, NeueNachricht};
pub use faden::Faltung;
pub use fehler::{Ergebnis, Fehler};
pub use kern::{Einrichtung, Kern};
pub use konto::{
    Anmeldeart, Kontoaenderung, Kontoeinstellungen, Kontoentwurf, Protokoll, Verbindungsdaten,
    Verschluesselung,
};
pub use registrierung::Anbieter;
pub use rueckweg::Rueckweg;
pub use schreiben::{
    ANHAENGE_HOECHSTENS, Datei, Schreibart, Schreibvorlage, Sendeauftrag, Zitat, adressen_als_feld,
    adressen_lesen,
    medientyp_raten,
};
pub use signatur::{
    SIGNATURBILD_HOECHSTENS, SIGNATURBILD_PIXEL_HOECHSTENS, Signatur, Signaturart, Signaturbild,
};
pub use schreibdokument::{
    Ausrichtung, Auszeichnung, Bild, Blockart, Eingebettet, Einfuegung, Inlinebild, Lauf,
    Schreibblock, Schreibdokument, Schriftgroesse,
};
pub use nachholen::Nachgeholt;
pub use sortierung::{Listenfilter, Sortierung};
pub use tresor::Tresor;
pub use vorschlaege::{
    Nanohiveort, Nanohivezugang, Unbeantwortet, Vorschlagsansicht, Vorschlagsfehler, Vorschlagsfeld,
    Vorschlagsliste, Vorschlagswirkung, Vorschlagszeile,
};
pub use ziehen::{Verschiebung, ordner_fuer_rolle};
#[cfg(feature = "test-support")]
pub use versand::{Sendestelle, absturz_vormerken};

/// Der feste Filter für jeden Logger einer Hülle — siehe
/// `mail_proto::protokoll`. Hier, damit keine Hülle mail-proto selbst kennen
/// muss.
pub use mail_proto::protokoll::{GESPRAECHIGE_ZIELE, protokoll_erlaubt};

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
