//! Der laufende Dienst: je Konto ein Abholer, daneben die Aktionen.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::{AbortHandle, JoinSet};

use crate::abholer::Abholer;
use crate::ablage::{Ablage, jetzt_ms};
use crate::aktionen::Aktionen;
use crate::nanohive::Nanohive;
use crate::postfach::Postfach;
use crate::wache::Wache;

/// So oft sieht der Dienst nach, ob Konten dazukamen oder gingen.
const KONTEN_ANSEHEN: Duration = Duration::from_secs(5);

/// Länger als alles, was von selbst endet: Eine große Mail zu laden darf eine
/// Viertelstunde dauern (`postfach.rs`).
pub const RUNDE_FRIST: Duration = Duration::from_secs(20 * 60);

/// Unter diesem Schlüssel steht in der Ablage, ob nanohive erreichbar ist.
pub const NANOHIVE: &str = "nanohive";

pub struct Dienst {
    pub ablage: Arc<Ablage>,
    pub postfach: Arc<dyn Postfach>,
    pub nanohive: Arc<Nanohive>,
    /// So oft fragt er jedes eingeschaltete Konto nach neuen Mails.
    pub takt: Duration,
    /// So lange darf eine Runde nicht vorankommen, bevor sie neu beginnt.
    /// Sonst [`RUNDE_FRIST`].
    pub frist: Duration,
}

impl Dienst {
    /// Läuft, bis jemand den Prozess beendet. Auch ein hartes Ende schadet
    /// nicht: Was zählt, steht vorher in der Ablage. Kehrt er zurück, ist ein
    /// Teil ausgefallen, ohne den es nicht geht, und die Antwort sagt, welcher.
    pub async fn laufen(self) -> String {
        let mut teile = JoinSet::new();
        self.nanohive_merken(false);
        let kanal = self.nanohive.kanal().await;
        self.nanohive_merken(true);
        let aktionen = Aktionen {
            ablage: self.ablage.clone(),
            postfach: self.postfach.clone(),
            nanohive: self.nanohive.clone(),
        };
        let aktionen = teile.spawn(aktionen.laufen(kanal.begun));

        let lesesperre = Arc::new(Semaphore::new(1));
        let mut abholer: HashMap<String, AbortHandle> = HashMap::new();
        let mut erreichbar = true;
        loop {
            match self.postfach.konten().await {
                Ok(konten) => {
                    abholer.retain(|konto_id, griff| {
                        let bleibt = konten.iter().any(|(id, _)| id == konto_id);
                        if !bleibt {
                            griff.abort();
                        }
                        // Endete einer von selbst, beginnt er unten neu.
                        bleibt && !griff.is_finished()
                    });
                    for (konto_id, adresse) in konten {
                        if abholer.contains_key(&konto_id) {
                            continue;
                        }
                        if let Err(fehler) = self.ablage.konto_aufnehmen(&konto_id, &adresse) {
                            tracing::error!(%fehler, "Konto nicht aufgenommen");
                            continue;
                        }
                        let teil = Abholer {
                            konto_id: konto_id.clone(),
                            ablage: self.ablage.clone(),
                            postfach: self.postfach.clone(),
                            nanohive: self.nanohive.clone(),
                            takt: self.takt,
                            wache: Wache::neu(self.frist),
                            max_text: kanal.max_text_bytes,
                            lesesperre: lesesperre.clone(),
                        };
                        abholer.insert(konto_id, teile.spawn(teil.laufen()));
                    }
                }
                Err(fehler) => tracing::error!(%fehler, "die Konten sind nicht lesbar"),
            }
            if self.nanohive.erreichbar() != erreichbar {
                erreichbar = !erreichbar;
                self.nanohive_merken(erreichbar);
            }
            tokio::time::sleep(KONTEN_ANSEHEN).await;
            while teile.try_join_next().is_some() {}
            if aktionen.is_finished() {
                return "Das Abholen der Aktionen ist abgebrochen.".into();
            }
        }
    }

    fn nanohive_merken(&self, erreichbar: bool) {
        let wort = if erreichbar { "da" } else { "weg" };
        let wert = format!("{wort} {}", jetzt_ms());
        if let Err(fehler) = self.ablage.dienst_merken(NANOHIVE, &wert) {
            tracing::error!(%fehler, "kanal.sqlite3");
        }
    }
}

fn riegelpfad(datenverzeichnis: &Path) -> PathBuf {
    datenverzeichnis.join("dienst.lock")
}

/// Zwei Dienste auf demselben Verzeichnis reichten alles doppelt weiter. Der
/// Riegel hält, solange die Datei offen ist, und fällt mit dem Prozess.
/// `None`: Es läuft schon einer.
pub fn riegel_nehmen(datenverzeichnis: &Path) -> std::io::Result<Option<File>> {
    let datei = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(riegelpfad(datenverzeichnis))?;
    match datei.try_lock() {
        Ok(()) => Ok(Some(datei)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(fehler)) => Err(fehler),
    }
}
