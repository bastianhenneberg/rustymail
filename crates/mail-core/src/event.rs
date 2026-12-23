//! Der Weg vom Kern zur Oberfläche.
//!
//! Die Oberfläche fragt nicht nach Änderungen, sie bekommt sie gesagt. Das ist
//! der Unterschied zwischen einer Liste, die sich beim Herunterziehen
//! aktualisiert, und einer, die beim Eintreffen einer Mail von selbst wächst
//! — und zwischen einem Kern, der still ist, und einem, der jede Sekunde
//! dreimal gefragt wird.

use crate::info::{Health, ThreadSummary};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    /// Ein Abgleich läuft. Die Oberfläche zeigt einen Streifen, keine Sperre.
    SyncRunning {
        account_id: String,
        folder_id: String,
    },
    /// `neue`: wie viele Kopfzeilen der Server geliefert hat. `geaendert`:
    /// ob sich im Bestand etwas getan hat (neu, Flaggen, entfernt) — nur dann
    /// muss eine Liste neu gelesen werden. Der Beobachter gleicht im Takt ab,
    /// und meistens ist nichts passiert.
    SyncFinished {
        account_id: String,
        folder_id: String,
        new_ones: u32,
        changed: bool,
    },
    /// Zeilen haben sich geändert — neue Mail, gelesen, markiert, verschoben.
    /// Die Oberfläche tauscht genau diese Zeilen, nicht die Liste.
    RowsChanged {
        folder_id: String,
        rows: Vec<ThreadSummary>,
    },
    RowsGone {
        folder_id: String,
        thread_ids: Vec<String>,
    },
    AccountHealth {
        account_id: String,
        health: Health,
    },
    /// Wirklich neue, ungelesene Post im Eingang — wofür eine
    /// Systembenachrichtigung gedacht ist. Kommt NACH dem `AbgleichFertig`
    /// desselben Abgleichs.
    ///
    /// `AbgleichFertig` taugt dafür nicht: `neue` zählt, was der Server
    /// geliefert hat, und JMAP liefert geänderte Nachrichten mit — es
    /// klingelte bei jedem „gelesen“ vom Telefon. Hier steht nur, was vorher
    /// nicht im Bestand war. Still bleibt der Kern beim ersten Abgleich
    /// eines Ordners seit dem Start (Altbestand, neues Konto), nach einer
    /// neuen UIDVALIDITY, bei Entwürfen, bei schon Gelesenem und bei dem,
    /// was hier selbst in den Eingang verschoben wurde (Rückgängig) oder
    /// schon in einem anderen Ordner des Kontos liegt (von einem anderen
    /// Gerät verschoben). Ob und wie es klingelt, entscheidet die Plattform.
    NewMail {
        account_id: String,
        folder_id: String,
        messages: Vec<NewMessage>,
    },
    /// Etwas ist schiefgegangen, aber nicht als Antwort auf einen Befehl —
    /// ein Abgleich im Hintergrund etwa. Gehört in eine stille Leiste, nicht
    /// in einen Dialog.
    Failure {
        text: String,
    },
}

/// Eine neue Nachricht, so weit eine Benachrichtigung sie braucht.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NewMessage {
    pub local_id: String,
    /// Das Gespräch, das ein Klick auf die Benachrichtigung öffnet.
    pub thread_id: String,
    /// Die Absenderadresse, wie sie in den Kopfzeilen steht.
    pub from: String,
    pub subject: String,
    pub sent_at: i64,
}

/// Von der Plattform implementiert: Swift-Klasse, Kotlin-Objekt, oder auf dem
/// Desktop ein Kanal in die GPUI-Schleife.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}
