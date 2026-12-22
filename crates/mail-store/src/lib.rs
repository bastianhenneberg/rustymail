//! Der lokale Speicher. SQLite, offline-first.
//!
//! Die App muss im Flugzeug lesbar sein und im Zug Entwürfe annehmen. Deshalb
//! ist die Datenbank nicht ein Zwischenspeicher vor dem Server, sondern die
//! Quelle, aus der die Oberfläche IMMER liest; der Abgleich schreibt hinein.
//! Eine Oberfläche, die direkt am Netz hängt, hat keinen Zustand, den sie
//! anzeigen kann, wenn das Netz fehlt.

use std::path::Path;

use rusqlite::Connection;

mod anhang;
mod assistent;
mod bilderfreigaben;
mod entwuerfe;
mod gegenueber;
mod konten;
mod liste;
mod nachholen;
mod nachrichten;
mod schlummern;
mod signaturen;
mod suche;
mod warteschlange;
pub use anhang::OhneBefund;
pub use assistent::Assistentzeile;
pub use entwuerfe::{
    Entwurfsbild, Entwurfsdatei, Entwurfsdateiinhalt, Entwurfsfelder, Entwurfskopf, Entwurfskopie, Entwurfszeile,
    Gespeichert, Serverentwurf, Versand,
};
pub use gegenueber::{Absenderzeile, Empfaengerzeile};
pub use konten::KontoZeile;
pub use liste::{Absenderangabe, Listenfilter, Listenmarke, Zeitfolge};
pub use nachholen::Bezuege;
pub use nachrichten::{
    Anhangzeile, Flaggenstand, Nachrichtendetail, Nachrichtenzeile, Ordnerstand, Threadzeile,
};
pub use schlummern::{
    GEWECKT_HALTEN_MS, SCHLUMMER_PRAEFIX, Schlummerzeile, schluesselwort_fuer, weckzeit_aus_flaggen,
};
pub use signaturen::{Signaturbildzeile, Signaturzeile};
pub use suche::{Suchzeile, ausdruck, suchform, suchwoerter};
pub use warteschlange::{Auftrag, VERSUCHE_MAX};

/// Die Wanderungen, in Reihenfolge. Nach vorne wird angehängt, Bestehendes
/// nie geändert: Eine veränderte Wanderung läuft auf Geräten, die sie schon
/// angewandt haben, nicht erneut — dort entsteht dann ein Schema, das es
/// nirgends sonst gibt.
const WANDERUNGEN: &[(&str, &str)] = &[
    ("001_grundgeruest", include_str!("schema/001_grundgeruest.sql")),
    ("002_flaggen_spalten", include_str!("schema/002_flaggen_spalten.sql")),
    ("003_absendername", include_str!("schema/003_absendername.sql")),
    ("004_abgleich_stand", include_str!("schema/004_abgleich_stand.sql")),
    ("005_suche", include_str!("schema/005_suche.sql")),
    ("006_entwuerfe", include_str!("schema/006_entwuerfe.sql")),
    ("007_schlummern", include_str!("schema/007_schlummern.sql")),
    ("008_entwurf_versand", include_str!("schema/008_entwurf_versand.sql")),
    ("009_html_signatur", include_str!("schema/009_html_signatur.sql")),
    ("010_formatiert", include_str!("schema/010_formatiert.sql")),
    ("011_empfaenger", include_str!("schema/011_empfaenger.sql")),
    ("012_bilderfreigaben", include_str!("schema/012_bilderfreigaben.sql")),
    ("013_sortierung", include_str!("schema/013_sortierung.sql")),
    ("014_nachholen", include_str!("schema/014_nachholen.sql")),
    ("015_anhang", include_str!("schema/015_anhang.sql")),
    ("016_assistent", include_str!("schema/016_assistent.sql")),
];

#[derive(Debug, thiserror::Error)]
pub enum Speicherfehler {
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

pub type Ergebnis<T> = Result<T, Speicherfehler>;

pub struct Speicher {
    verbindung: Connection,
}

impl Speicher {
    /// Öffnet die Datenbank unter `pfad` und wandert sie auf den aktuellen
    /// Stand. Der Pfad kommt von der Plattform — auf Mobile darf sich der
    /// Kern kein Verzeichnis aussuchen.
    pub fn oeffnen(pfad: &Path) -> Ergebnis<Self> {
        let verbindung = Connection::open(pfad)?;
        Self::einrichten(verbindung)
    }

    /// Im Speicher, für Tests.
    pub fn fluechtig() -> Ergebnis<Self> {
        let verbindung = Connection::open_in_memory()?;
        Self::einrichten(verbindung)
    }

    fn einrichten(verbindung: Connection) -> Ergebnis<Self> {
        // WAL: Lesen blockiert nicht, während der Abgleich schreibt. Ohne das
        // steht die Liste still, solange im Hintergrund eingetragen wird.
        verbindung.pragma_update(None, "journal_mode", "WAL")?;
        verbindung.pragma_update(None, "synchronous", "NORMAL")?;
        // Fremdschlüssel sind in SQLite je Verbindung abgeschaltet. Ohne
        // diese Zeile sind alle ON DELETE CASCADE oben Dekoration.
        verbindung.pragma_update(None, "foreign_keys", true)?;

        let mut speicher = Self { verbindung };
        speicher.wandern()?;
        Ok(speicher)
    }

    fn wandern(&mut self) -> Ergebnis<()> {
        self.verbindung.execute_batch(
            "CREATE TABLE IF NOT EXISTS wanderungen (
                name        TEXT PRIMARY KEY,
                gelaufen_am INTEGER NOT NULL
            ) STRICT;",
        )?;

        for (name, sql) in WANDERUNGEN {
            let schon: bool = self.verbindung.query_row(
                "SELECT EXISTS (SELECT 1 FROM wanderungen WHERE name = ?1)",
                [name],
                |zeile| zeile.get(0),
            )?;
            if schon {
                continue;
            }

            // Eine Wanderung ist ganz oder gar nicht gelaufen. Ohne die
            // Transaktion bleibt bei einem Fehler in der Mitte der Datei ein
            // halbes Schema zurück, und der nächste Start hält es für fertig.
            let zweig = self.verbindung.transaction()?;
            zweig.execute_batch(sql)?;
            zweig.execute(
                "INSERT INTO wanderungen (name, gelaufen_am) VALUES (?1, unixepoch() * 1000)",
                [name],
            )?;
            zweig.commit()?;
            tracing::info!(wanderung = name, "angewandt");
        }

        Ok(())
    }

    pub fn verbindung(&self) -> &Connection {
        &self.verbindung
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_entsteht_und_wandert_nur_einmal() {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        let tabellen: i64 = speicher
            .verbindung()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'nachrichten'",
                [],
                |z| z.get(0),
            )
            .expect("Abfrage");
        assert_eq!(tabellen, 1);

        // Ein zweiter Lauf darf nicht scheitern — sonst bricht jeder zweite
        // App-Start.
        let gelaufen: i64 = speicher
            .verbindung()
            .query_row("SELECT count(*) FROM wanderungen", [], |z| z.get(0))
            .expect("Abfrage");
        assert_eq!(gelaufen, WANDERUNGEN.len() as i64);
    }

    /// Ein Gerät, das bei Fassung 11 steht und schon Post hat: Die Freigaben
    /// kommen dazu, der Bestand bleibt.
    #[test]
    fn fassung_zwoelf_kommt_auf_einer_bestehenden_datenbank_dazu() {
        let verbindung = Connection::open_in_memory().expect("Datenbank");
        verbindung
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
        for (name, sql) in &WANDERUNGEN[..11] {
            verbindung.execute_batch(sql).expect(name);
            verbindung
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        verbindung
            .execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
                [],
            )
            .expect("Bestand");

        let speicher = Speicher::einrichten(verbindung).expect("wandern");
        assert!(speicher.bilderfreigaben().expect("leer").is_empty());
        speicher.bilderfreigabe_setzen("b@x.de").expect("setzen");
        speicher.bilderfreigabe_setzen("a@x.de").expect("setzen");
        speicher.bilderfreigabe_setzen("a@x.de").expect("doppelt");
        assert_eq!(speicher.bilderfreigaben().expect("lesen"), ["a@x.de", "b@x.de"]);
        assert!(speicher.konto("k1").expect("lesen").is_some());
    }

    /// Ein Gerät, das bei Fassung 12 steht: Jeder Ordner bleibt, und keiner
    /// hat schon eine Sortierung.
    #[test]
    fn fassung_dreizehn_kommt_auf_einer_bestehenden_datenbank_dazu() {
        let verbindung = Connection::open_in_memory().expect("Datenbank");
        verbindung
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
        for (name, sql) in &WANDERUNGEN[..12] {
            verbindung.execute_batch(sql).expect(name);
            verbindung
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        verbindung
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                   VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad, uidnext)
                   VALUES ('k1/INBOX', 'k1', 'INBOX', 7), ('k1/Sent', 'k1', 'Sent', 9);",
            )
            .expect("Bestand");

        let speicher = Speicher::einrichten(verbindung).expect("wandern");
        assert_eq!(speicher.sortierung("k1/INBOX").expect("lesen"), None);
        speicher
            .sortierung_merken("k1/INBOX", "absender")
            .expect("merken");
        assert_eq!(
            speicher.sortierung("k1/INBOX").expect("lesen").as_deref(),
            Some("absender")
        );
        assert_eq!(speicher.sortierung("k1/Sent").expect("lesen"), None);
        let stand = speicher.ordnerstand("k1/INBOX").expect("lesen");
        assert_eq!(stand.expect("Bestand").uidnext, Some(7));
    }

    /// Ein Gerät, das bei Fassung 14 steht: Seine Post ist noch offen, jede
    /// wird einmal gefragt, und der Befund einer geladenen Mail bleibt.
    #[test]
    fn fassung_fuenfzehn_kommt_auf_einer_bestehenden_datenbank_dazu() {
        let verbindung = Connection::open_in_memory().expect("Datenbank");
        verbindung
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
        for (name, sql) in &WANDERUNGEN[..14] {
            verbindung.execute_batch(sql).expect(name);
            verbindung
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        verbindung
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                   VALUES ('k', 'b', 'a', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad) VALUES ('o', 'k', 'INBOX');
                 INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('o/1', 'k', 'o', '1', 't1', 1), ('o/2', 'k', 'o', '2', 't2', 2),
                        ('o/3', 'k', 'o', '3', 't3', 3);",
            )
            .expect("Bestand");

        let mut speicher = Speicher::einrichten(verbindung).expect("wandern");
        let offen = |speicher: &Speicher, anzahl, ab| -> Vec<String> {
            let offen = speicher.ohne_anhangbefund("o", anzahl, ab).expect("lesen");
            offen.into_iter().map(|mail| mail.server_kennung).collect()
        };
        assert_eq!(offen(&speicher, 2, 0), ["3", "2"], "neueste zuerst");
        assert_eq!(offen(&speicher, 2, 1), ["2", "1"]);

        // Mail 3 wird geladen, während der Server noch gefragt wird.
        speicher
            .anhaenge_schreiben("o/3", &[], false)
            .expect("Körper");
        let befunde = [("3".to_owned(), true), ("2".to_owned(), true)];
        let neu = speicher.anhangbefund_schreiben("o", &befunde);
        assert_eq!(neu.expect("schreiben"), 1);
        assert_eq!(offen(&speicher, 9, 0), ["1"]);
        let gezeigt = speicher.threads("o", None, 9).expect("Liste");
        let gezeigt: Vec<_> = gezeigt.iter().map(|zeile| zeile.hat_anhang).collect();
        assert_eq!(gezeigt, [false, true, false]);
    }

    #[test]
    fn fremdschluessel_greifen() {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        // Ohne eingeschaltete Fremdschlüssel ginge das durch.
        let fehlschlag = speicher.verbindung().execute(
            "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'gibtesnicht', 'INBOX')",
            [],
        );
        assert!(fehlschlag.is_err(), "Fremdschlüssel sind nicht aktiv");
    }
}
