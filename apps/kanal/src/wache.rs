//! Wacht darüber, dass eine Runde vorankommt.
//!
//! Gemessen wird je Schritt, nicht je Runde: Nach einem langen Ausfall liegen
//! tausend Mails da, und die Runde dauert, ohne zu hängen.

use std::future::Future;
use std::pin::pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

pub struct Wache {
    frist: Duration,
    stand: Mutex<Stand>,
}

struct Stand {
    schritt: &'static str,
    /// Bis dahin muss der nächste Schritt begonnen haben.
    bis: Instant,
}

/// Die Runde kam nicht voran und ist abgebrochen.
#[derive(Debug, PartialEq, Eq)]
pub struct Haengt {
    pub schritt: &'static str,
}

impl Wache {
    pub fn neu(frist: Duration) -> Self {
        Self {
            frist,
            stand: Mutex::new(Stand {
                schritt: "",
                bis: Instant::now(),
            }),
        }
    }

    fn stand(&self) -> MutexGuard<'_, Stand> {
        self.stand.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Es geht voran: Ab jetzt läuft die Frist neu.
    pub fn schritt(&self, schritt: &'static str) {
        *self.stand() = Stand {
            schritt,
            bis: Instant::now() + self.frist,
        };
    }

    /// Eine verlangte Pause ist kein Hängen. Sie beginnt die Frist aber nicht
    /// neu, sonst hinge eine Runde aus lauter Pausen unbemerkt.
    pub fn pause(&self, pause: Duration) {
        let mut stand = self.stand();
        stand.bis = stand.bis.max(Instant::now() + pause);
    }

    /// Lässt `arbeit` laufen, solange sie vorankommt. Danach ist sie
    /// verworfen, an der Stelle, an der sie gerade wartete.
    pub async fn bewachen<T>(&self, arbeit: impl Future<Output = T>) -> Result<T, Haengt> {
        self.schritt("die Runde beginnen");
        let mut arbeit = pin!(arbeit);
        loop {
            let bis = self.stand().bis;
            tokio::select! {
                biased;
                () = tokio::time::sleep_until(bis) => {
                    let stand = self.stand();
                    if stand.bis <= Instant::now() {
                        return Err(Haengt { schritt: stand.schritt });
                    }
                }
                ergebnis = &mut arbeit => return Ok(ergebnis),
            }
        }
    }
}
