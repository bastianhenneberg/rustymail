//! New mail while the app is closed: the server wakes the device through a
//! push service (JMAP `PushSubscription`, RFC 8620 §7.2).
//!
//! The split between core and shell: the shell knows the push service (on
//! Android a UnifiedPush distributor), gets an address from it, opens what
//! arrives there with the device's keys (RFC 8291) and hands it over here.
//! The core talks to the mail server. It keeps nothing of its own about it:
//! what is subscribed stands at the server, found again by the device id.
//!
//! What arrives is only a ring, never mail: which account, and that
//! something was delivered. Sender and subject come from the sync that
//! follows, over the account's own connection.
//!
//! IMAP has nothing like it. There every call here answers "not possible".

use serde_json::Value;

use crate::core::{Core, CorePostOffice, store_error};
use crate::error::{CoreError, Result};
use crate::watcher::PostOffice;

/// What the server of an account needs for push.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PushServer {
    /// The key the server signs its pushes with (RFC 9749). Some push
    /// services give out an address only for a named key.
    pub vapid_key: Option<String>,
}

/// Where the device takes pushes, and the keys the server encrypts with.
/// Whoever has the address can wake the device: never in a log.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PushTarget {
    pub url: String,
    pub p256dh: String,
    pub auth: String,
}

impl std::fmt::Debug for PushTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PushTarget(<redacted>)")
    }
}

/// What `push_received` did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum PushOutcome {
    /// The subscription is confirmed: from now on the server rings.
    Confirmed,
    /// The server rang, and the inbox is synced.
    Synced,
    /// Nothing the core knows, or the verification of a replaced subscription.
    Ignored,
}

/// What the server sent through the push service.
#[derive(Debug, PartialEq, Eq)]
enum PushMessage {
    /// The first message to a new address; the code goes back to the server.
    Verification {
        subscription_id: String,
        code: String,
    },
    /// Something was delivered.
    StateChange,
}

/// `None`: not a message of JMAP push. A newer server may send more kinds;
/// that is no error.
fn read_message(content: &[u8]) -> Option<PushMessage> {
    let message: Value = serde_json::from_slice(content).ok()?;
    let text = |field: &str| message.get(field)?.as_str().map(str::to_owned);
    match message.get("@type")?.as_str()? {
        "PushVerification" => Some(PushMessage::Verification {
            subscription_id: text("pushSubscriptionId")?,
            code: text("verificationCode")?,
        }),
        "StateChange" => Some(PushMessage::StateChange),
        _ => None,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// What the account's server needs for push; `None`: it has none
    /// (IMAP). For IMAP this asks nobody.
    pub async fn push_server(&self, account_id: String) -> Result<Option<PushServer>> {
        let backend = self.backend(&account_id)?;
        let Some(push) = backend.push_subscriptions() else {
            return Ok(None);
        };
        Ok(Some(PushServer {
            vapid_key: push.vapid_key().await?,
        }))
    }

    /// Asks the server to ring at `target` when mail is delivered. It
    /// replaces what this device had there. The server answers with a
    /// verification through the push service, for `push_received`; it rings
    /// only after that. The verification may fail to come: Stalwart sends
    /// one per account and minute, and may drop a second one (measured with
    /// 0.16.13 and 1.2.4). Then subscribe again, minutes later.
    pub async fn push_subscribe(
        &self,
        account_id: String,
        device_id: String,
        target: PushTarget,
    ) -> Result<()> {
        let backend = self.backend(&account_id)?;
        let Some(push) = backend.push_subscriptions() else {
            return Err(CoreError::pending("push"));
        };
        let target = mail_proto::PushTarget {
            url: target.url,
            p256dh: target.p256dh,
            auth: target.auth,
        };
        Ok(push.subscribe(&device_id, &target).await?)
    }

    /// Extends the subscription; servers let it run out (Stalwart after 7
    /// days). `false`: there is none any more — `push_subscribe` again.
    pub async fn push_renew(&self, account_id: String, device_id: String) -> Result<bool> {
        let backend = self.backend(&account_id)?;
        match backend.push_subscriptions() {
            Some(push) => Ok(push.renew(&device_id).await?),
            None => Ok(false),
        }
    }

    /// The server is to stop ringing: push switched off, or the account
    /// about to be removed (before `remove_account`, which takes the login).
    pub async fn push_unsubscribe(&self, account_id: String, device_id: String) -> Result<()> {
        let backend = self.backend(&account_id)?;
        match backend.push_subscriptions() {
            Some(push) => Ok(push.unsubscribe(&device_id).await?),
            None => Ok(()),
        }
    }

    /// What arrived through the push service for this account, already
    /// decrypted. A verification goes back to the server; a ring syncs the
    /// inbox, and new mail is reported as `Event::NewMail` before this
    /// returns — also if the app was started only by this push.
    pub async fn push_received(&self, account_id: String, content: Vec<u8>) -> Result<PushOutcome> {
        match read_message(&content) {
            Some(PushMessage::Verification {
                subscription_id,
                code,
            }) => {
                let backend = self.backend(&account_id)?;
                let Some(push) = backend.push_subscriptions() else {
                    return Ok(PushOutcome::Ignored);
                };
                if push.confirm(&subscription_id, &code).await? {
                    Ok(PushOutcome::Confirmed)
                } else {
                    Ok(PushOutcome::Ignored)
                }
            }
            Some(PushMessage::StateChange) => {
                self.sync_after_push(account_id).await?;
                Ok(PushOutcome::Synced)
            }
            None => {
                tracing::info!(%account_id, "push message of an unknown kind");
                Ok(PushOutcome::Ignored)
            }
        }
    }
}

impl Core {
    async fn sync_after_push(&self, account_id: String) -> Result<()> {
        let post_office = CorePostOffice {
            core: self.self_ref.clone(),
            account_id: account_id.clone(),
        };
        let (inbox, _) = post_office.inbox().await?;
        // The first sync of a run is quiet otherwise: what it brings may
        // be days old. Here the server has just said that something was
        // delivered, and usually this push started the process. An inbox
        // that was never synced stays quiet all the same: everything in it
        // is old stock.
        let synced_before = self
            .store()?
            .synced_folders(&account_id)
            .map_err(store_error)?
            .contains(&inbox);
        if synced_before {
            self.new_mail_ledger.expect_new_mail(&inbox);
        }
        post_office.sync(&inbox).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_and_ring_as_stalwart_sends_them() {
        assert_eq!(
            read_message(
                br#"{"@type":"PushVerification","pushSubscriptionId":"c","verificationCode":"AWEP"}"#
            ),
            Some(PushMessage::Verification {
                subscription_id: "c".into(),
                code: "AWEP".into(),
            })
        );
        assert_eq!(
            read_message(br#"{"@type":"StateChange","changed":{"c":{"EmailDelivery":"sae"}}}"#),
            Some(PushMessage::StateChange)
        );
    }

    #[test]
    fn anything_else_is_no_message() {
        for content in [
            &b"hello"[..],
            b"{}",
            b"[1]",
            br#"{"@type":"EmailPush"}"#,
            br#"{"@type":"PushVerification","pushSubscriptionId":"c"}"#,
            b"\xff\xfe",
        ] {
            assert_eq!(read_message(content), None);
        }
    }

    #[test]
    fn the_address_is_not_in_debug_output() {
        let target = PushTarget {
            url: "https://push.example/secret-topic".into(),
            p256dh: "key".into(),
            auth: "shared".into(),
        };
        assert_eq!(format!("{target:?}"), "PushTarget(<redacted>)");
    }
}
