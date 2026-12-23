//! Die Abgleich-Maschine.
//!
//! Hier liegt der Teil, der sich nicht nachträglich einbauen lässt. Ein
//! Client, der beim Start einfach „die letzten 50 Nachrichten" holt,
//! funktioniert in der Vorführung und fällt im Betrieb auf:
//!
//! - Ein Ordner mit 40.000 Nachrichten wird bei jedem Start neu gelesen.
//! - Eine Flagge, die am Telefon gesetzt wurde, kommt am Rechner nie an.
//! - Der Server wird gewechselt, UIDVALIDITY ändert sich, und von da an
//!   zeigt die App Nachrichten, die es nicht gibt.
//!
//! Dagegen stehen drei Dinge, und die gehören von Anfang an hinein:
//! `uidvalidity` je Ordner, `highestmodseq` für die Flaggen (CONDSTORE), und
//! eine Warteschlange für alles, was lokal passiert ist.

use serde::{Deserialize, Serialize};

pub mod threading;

/// Was wir über den Stand eines Ordners wissen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderState {
    pub folder_id: String,
    /// Ändert sich dieser Wert, ist JEDE gespeicherte UID dieses Ordners
    /// wertlos. Das ist kein Sonderfall: Serverumzüge, Wiederherstellungen
    /// aus einer Sicherung und manche Anbieter beim Tarifwechsel lösen es
    /// aus.
    pub uidvalidity: Option<u32>,
    /// Mit CONDSTORE lässt sich nach „alles, was sich seit X geändert hat"
    /// fragen, statt den Ordner durchzuzählen.
    pub highestmodseq: Option<u64>,
    pub highest_uid: Option<u32>,
    pub synced_at: Option<i64>,
}

/// Was der Abgleich zu tun beschlossen hat. Als eigener Typ, damit die
/// Entscheidung prüfbar ist, ohne einen Server zu brauchen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncPlan {
    /// Nichts zu tun.
    Nothing,
    /// Nur die Neuen holen, ab dieser UID.
    FromUid(u32),
    /// Nur die Änderungen holen (CHANGEDSINCE).
    SinceModseq(u64),
    /// Alles verwerfen und neu lesen. UIDVALIDITY hat sich geändert — die
    /// einzige Antwort darauf, die keine Geister hinterlässt.
    FromScratch { reason: String },
}

pub fn determine_sync_plan(local: &FolderState, server: &mail_proto::Folder) -> SyncPlan {
    match (local.uidvalidity, server.uidvalidity) {
        (Some(old_value), Some(new_value)) if old_value != new_value => SyncPlan::FromScratch {
            reason: format!("UIDVALIDITY {old_value} → {new_value}"),
        },
        (None, _) => SyncPlan::FromScratch {
            reason: "noch nie abgeglichen".to_owned(),
        },
        _ => match (local.highestmodseq, server.highestmodseq) {
            (Some(old_value), Some(new_value)) if new_value > old_value => {
                SyncPlan::SinceModseq(old_value)
            }
            (Some(old_value), Some(new_value)) if new_value == old_value => SyncPlan::Nothing,
            _ => match local.highest_uid {
                Some(uid) => SyncPlan::FromUid(uid + 1),
                None => SyncPlan::FromScratch {
                    reason: "kein Stand".to_owned(),
                },
            },
        },
    }
}

/// Eine lokale Änderung, die noch zum Server muss.
///
/// Jede Art muss **idempotent wiederholbar** sein. Das Netz bricht mitten im
/// Senden weg, und beim nächsten Start weiß niemand, ob der Server die
/// Operation gesehen hat. „Als gelesen markieren" zweimal ist harmlos;
/// „verschieben" zweimal nicht — deshalb trägt `Verschieben` die Zielkennung
/// und nicht „einen Ordner weiter".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum PendingOperation {
    #[serde(rename = "FlaggeSetzen")]
    SetFlag {
        #[serde(rename = "nachricht_id")]
        local_id: String,
        #[serde(rename = "flagge")]
        flag: String,
        #[serde(rename = "gesetzt")]
        set: bool,
    },
    #[serde(rename = "Verschieben")]
    Move {
        #[serde(rename = "nachricht_id")]
        local_id: String,
        #[serde(rename = "nach_ordner_id")]
        to_folder_id: String,
    },
    #[serde(rename = "Senden")]
    Send {
        #[serde(rename = "entwurf_id")]
        draft_id: String,
    },
    /// Die Kopie in „Gesendet" ablegen. Eigene Operation, weil sie auch dann
    /// nachgeholt werden muss, wenn das Senden längst geklappt hat — sonst
    /// fehlt die Kopie still.
    #[serde(rename = "InGesendetAblegen")]
    CopyToSent {
        #[serde(rename = "entwurf_id")]
        draft_id: String,
    },
    /// Eine Nachricht aus einem Ordner zurückholen, in dem sie unter einer
    /// unbekannten Kennung liegt: nach einem Verschieben (IMAP vergibt im
    /// Ziel eine neue UID, die async-imap nicht herausgibt) oder aus
    /// „Schlummern". Gefunden wird sie über die Message-ID. Wiederholbar:
    /// Findet sich nichts mehr, ist sie schon zurück — oder ein anderes
    /// Gerät hat sie geholt.
    #[serde(rename = "Zurueckholen")]
    MoveBack {
        message_id: String,
        #[serde(rename = "von_ordner_id")]
        from_folder_id: String,
        #[serde(rename = "nach_ordner_id")]
        to_folder_id: String,
        /// \Seen wegnehmen — beim Wecken, damit sie auffällt.
        #[serde(rename = "ungelesen", default)]
        unread: bool,
        /// Das Schlüsselwort, das wegkommt (`$schlummer-…`).
        #[serde(rename = "schluesselwort_weg", default)]
        remove_keyword: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_folder(uidvalidity: Option<u32>, modseq: Option<u64>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: "INBOX".into(),
            name: "INBOX".into(),
            delimiter: '/',
            total: 0,
            unread: 0,
            role: None,
            uidvalidity,
            highestmodseq: modseq,
        }
    }

    fn local(uidvalidity: Option<u32>, modseq: Option<u64>, uid: Option<u32>) -> FolderState {
        FolderState {
            folder_id: "o1".into(),
            uidvalidity,
            highestmodseq: modseq,
            highest_uid: uid,
            synced_at: Some(0),
        }
    }

    #[test]
    fn changed_uidvalidity_forces_full_reread() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), Some(10), Some(500)),
            &server_folder(Some(2), Some(10)),
        );
        assert!(matches!(sync_plan, SyncPlan::FromScratch { .. }));
    }

    #[test]
    fn same_modseq_means_nothing_to_do() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), Some(10), Some(500)),
            &server_folder(Some(1), Some(10)),
        );
        assert_eq!(sync_plan, SyncPlan::Nothing);
    }

    #[test]
    fn without_condstore_fetches_from_last_uid() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), None, Some(500)),
            &server_folder(Some(1), None),
        );
        assert_eq!(sync_plan, SyncPlan::FromUid(501));
    }
}
