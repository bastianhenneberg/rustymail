//! Absenderprüfung: Was eine Mail über ihre Herkunft beweisen kann.
//!
//! `trust.rs` ist wortgleich `src/trust.rs` aus nanohive-mail, Stand `3fee141`
//! (dort MIT oder Apache-2.0, hier MIT). Die Regel wurde dort mehrmals umgangen
//! und nachgebessert; eine zweite Fassung liefe auseinander. Deshalb hier
//! unverändert und englisch, und Änderungen nur zusammen mit neuen Tests.
//! Nur hier steht `stalwart.rs`: der Beweis aus den Zeilen von Stalwart, für
//! Aufrufer, die diesen Schreiber ausdrücklich nennen. Er liest die Zeilen
//! selbst und strenger; beide Fassungen hält [`Headers`] nebeneinander.
//!
//! **Nicht mit `mail_core::bilderfreigabe` zusammenlegen.** Dort lädt bei einem
//! Irrtum ein Zählpixel, hier läse ein Fremder mit. Deshalb genügt hier kein
//! `dkim=pass`, ein fehlender Kopf beweist nichts, und der Name des eigenen
//! Servers (`receiver`) ist Pflicht.

mod stalwart;
mod trust;

pub use stalwart::Schreiber;

/// Die Kopfzeilen einer Mail. Alles aus `trust.rs` gilt unverändert, dazu
/// kommt [`Headers::prove_by`].
pub struct Headers {
    gelesen: trust::Headers,
    /// `None`, wenn die Zeilen des Servers nicht streng zu lesen waren.
    streng: Option<stalwart::Felder>,
}

impl Headers {
    pub fn of(raw: &[u8]) -> Self {
        Self {
            gelesen: trust::Headers::of(raw),
            streng: stalwart::felder(raw),
        }
    }
}

impl std::ops::Deref for Headers {
    type Target = trust::Headers;

    fn deref(&self) -> &trust::Headers {
        &self.gelesen
    }
}
