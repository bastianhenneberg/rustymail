//! Mit wem ein Gespräch geführt wird — für das Absenderbild der Mailliste.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// So viel vom Anfang einer Mail reicht für ihre Kopfzeilen. Der Rest sind
/// Anhänge, und die würde SQLite sonst je Listenzeile ganz lesen.
const KOPF_HOECHSTENS: u32 = 64 * 1024;

/// Wer eine Nachricht geschickt hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absenderzeile {
    pub name: Option<String>,
    pub adresse: String,
    /// Der Anfang der Rohfassung — nur, wo der Name fehlt und sie geholt ist.
    /// Bis #11648 hat der Abgleich keine Namen abgelegt; für diesen Bestand
    /// stehen sie nur dort.
    pub kopf: Option<Vec<u8>>,
}

impl Speicher {
    /// Name und Adresse des letzten Absenders in einem Gespräch, der nicht
    /// `eigene_adresse` ist. Mit `ordner_id` nur aus diesem Ordner, sonst aus
    /// dem ganzen Konto.
    pub fn letzter_fremder_absender(
        &self,
        konto_id: &str,
        ordner_id: Option<&str>,
        thread_schluessel: &str,
        eigene_adresse: &str,
    ) -> Ergebnis<Option<Absenderzeile>> {
        // `+`: Über das Gespräch sind es eine Handvoll Zeilen, über den
        // Ordner liefe SQLite ihn ganz ab (wie in `suche.rs`).
        let treffer = self
            .verbindung()
            .prepare_cached(
                "SELECT n.von_name, n.von_adresse,
                        CASE WHEN n.von_name IS NULL THEN substr(k.roh, 1, ?5) END
                 FROM nachrichten n
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.thread_schluessel = ?1 AND +n.konto_id = ?2
                   AND (?3 IS NULL OR +n.ordner_id = ?3)
                   AND trim(n.von_adresse) <> ''
                   AND lower(trim(n.von_adresse)) <> lower(trim(?4))
                 ORDER BY n.gesendet_am DESC LIMIT 1",
            )?
            .query_row(
                params![
                    thread_schluessel,
                    konto_id,
                    ordner_id,
                    eigene_adresse,
                    KOPF_HOECHSTENS
                ],
                |zeile| {
                    Ok(Absenderzeile {
                        name: zeile.get(0)?,
                        adresse: zeile.get(1)?,
                        kopf: zeile.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(treffer)
    }

    /// Der Anfang der neuesten Nachricht eines Gesprächs in einem Ordner, mit
    /// ihren Kopfzeilen. `None`, solange ihr Körper nicht geholt ist: Die
    /// Empfänger stehen nur dort.
    pub fn kopf_der_neuesten(
        &self,
        ordner_id: &str,
        thread_schluessel: &str,
    ) -> Ergebnis<Option<Vec<u8>>> {
        let kopf = self
            .verbindung()
            .prepare_cached(
                "SELECT substr(k.roh, 1, ?3) FROM nachrichten n
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.thread_schluessel = ?1 AND +n.ordner_id = ?2
                 ORDER BY n.gesendet_am DESC LIMIT 1",
            )?
            .query_row(
                params![thread_schluessel, ordner_id, KOPF_HOECHSTENS],
                |zeile| zeile.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?;
        Ok(kopf.flatten())
    }
}
