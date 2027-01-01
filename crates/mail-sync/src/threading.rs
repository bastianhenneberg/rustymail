//! Grouping messages into threads.
//!
//! Not a full JWZ tree: a thread list needs **groups**, not a hierarchy.
//! Whoever builds the tree only to flatten it afterwards has done work that
//! nobody sees.
//!
//! Two paths lead together:
//!
//! 1. **References and In-Reply-To.** The reliable path. Every id in these
//!    headers that we already know pulls the message into that id's thread.
//! 2. **The subject — but only with a reply prefix.** Some senders (form
//!    mailboxes, old industry software, some phone clients) set no
//!    References at all. Without a fallback every reply then ends up as a
//!    thread of its own.
//!
//! The subject fallback is narrow on purpose: **only when the subject
//! carries `Re:`/`AW:`/`WG:`/`Fwd:`.** Otherwise every message with the
//! subject "Rechnung" (invoice) would end up in one giant thread — and
//! merging two matters is worse than tearing one apart: the torn one is
//! visible, the merged one leads to someone answering the wrong mail.

use mail_proto::reference::prefix_len;
pub use mail_proto::reference::{clean_id, is_reply};

/// What the assignment resulted in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// The key the message will be filed under from now on.
    pub key: String,
    /// Threads that become one through this message. That happens when a
    /// reply references two threads that were separate until now — and it
    /// really does happen, for instance when someone answers two mails at once.
    pub merges: Vec<String>,
}

/// Where the known assignments come from. A trait, so the computation stays
/// testable without a database.
pub trait KnownThreads {
    /// The thread key of a known Message-Id.
    fn by_message_id(&self, message_id: &str) -> Option<String>;
    /// The thread key for a normalised subject — only for the fallback, and
    /// only within a sensible time window. What "sensible" means is up to the
    /// implementation; four weeks is a usable value. It is measured from the
    /// `sent_at` of the message looking for a thread: that message may itself
    /// be years old.
    fn by_subject(&self, normalized_subject: &str, sent_at: i64) -> Option<String>;
    /// The threads in which someone already replies to this Message-Id. When
    /// catching up on older mail, the original arrives after its reply and
    /// itself knows nothing about it.
    fn replying_to(&self, _message_id: &str) -> Vec<String> {
        Vec::new()
    }
}

/// A message as it enters the assignment.
#[derive(Debug, Clone)]
pub struct ThreadInput {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub sent_at: i64,
}

/// The result for a whole batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    /// The thread key for each input, in the same order.
    pub key: Vec<String>,
    /// Existing threads that move together: (from, to).
    pub merges: Vec<(String, String)>,
}

/// Assigns a whole batch at once — **independent of order**.
///
/// This is where the naive approach breaks. Processing message by message,
/// the original has to come before its reply, otherwise the reply opens a
/// thread of its own and the original afterwards a second one. "Then sort by
/// date" sounds like the solution and is not one: two mails of the same
/// second have no reliable order, senders with a wrongly set clock are
/// everyday reality, and when older pages are loaded the reply comes first
/// anyway.
///
/// Hence: first every message into its own set, then every known reference
/// as a link between two sets, and at the end every set carries a key.
/// Whoever is already in the database dictates its key — an existing thread
/// should not be renamed just because a reply arrives.
pub fn group(batch: &[ThreadInput], known: &impl KnownThreads) -> Grouping {
    use std::collections::{HashMap, HashSet};

    // Minimal union-find structure over strings.
    struct DisjointSets {
        parents: HashMap<String, String>,
    }

    impl DisjointSets {
        fn make_set(&mut self, key: &str) {
            self.parents
                .entry(key.to_owned())
                .or_insert_with(|| key.to_owned());
        }

        fn root(&mut self, key: &str) -> String {
            let mut current = key.to_owned();
            loop {
                let parent = match self.parents.get(&current) {
                    Some(parent) => parent.clone(),
                    None => {
                        self.make_set(&current);
                        return current;
                    }
                };
                if parent == current {
                    return current;
                }
                current = parent;
            }
        }

        fn connect(&mut self, left: &str, right: &str) {
            let (a, b) = (self.root(left), self.root(right));
            if a != b {
                // The smaller string becomes the root — purely for
                // determinism: the same batch must give the same result
                // twice, otherwise threads move around on every sync.
                let (winner, loser) = if a <= b { (a, b) } else { (b, a) };
                self.parents.insert(loser, winner);
            }
        }
    }

    let mut sets = DisjointSets {
        parents: HashMap::new(),
    };
    let mut from_database: HashSet<String> = HashSet::new();

    // Step 1: an own key per message.
    let own_keys: Vec<String> = batch
        .iter()
        .map(|input| {
            let normalized = normalize_subject(&input.subject);
            match input.message_id.as_deref() {
                Some(id) if !id.trim().is_empty() => clean_id(id),
                _ => format!("betreff:{normalized}"),
            }
        })
        .collect();

    for key in &own_keys {
        sets.make_set(key);
    }

    // Which entry in the batch carries which id.
    let mut ids: HashMap<String, usize> = HashMap::new();
    for (index, input) in batch.iter().enumerate() {
        if let Some(id) = input.message_id.as_deref() {
            ids.insert(clean_id(id), index);
        }
    }

    // Step 2: connect references.
    for (index, input) in batch.iter().enumerate() {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(parents) = input.in_reply_to.as_deref() {
            candidates.push(clean_id(parents));
        }
        candidates.extend(input.references.iter().rev().map(|value| clean_id(value)));

        let mut connected = false;
        for candidate in &candidates {
            if let Some(&other) = ids.get(candidate) {
                if other != index {
                    sets.connect(&own_keys[index], &own_keys[other]);
                    connected = true;
                }
            } else if let Some(existing) = known.by_message_id(candidate) {
                sets.make_set(&existing);
                from_database.insert(existing.clone());
                sets.connect(&own_keys[index], &existing);
                connected = true;
            }
        }

        let replies = input
            .message_id
            .as_deref()
            .map(clean_id)
            .filter(|id| !id.is_empty())
            .map(|id| known.replying_to(&id))
            .unwrap_or_default();
        for existing in replies {
            sets.make_set(&existing);
            from_database.insert(existing.clone());
            sets.connect(&own_keys[index], &existing);
            connected = true;
        }

        // Step 3: the narrow subject fallback — only without a reference hit
        // and only with a reply prefix.
        if !connected && is_reply(&input.subject) {
            let normalized = normalize_subject(&input.subject);
            if normalized.is_empty() {
                continue;
            }

            let in_batch = batch.iter().enumerate().find(|(other, candidate)| {
                *other != index && normalize_subject(&candidate.subject) == normalized
            });

            if let Some((other, _)) = in_batch {
                sets.connect(&own_keys[index], &own_keys[other]);
            } else if let Some(existing) = known.by_subject(&normalized, input.sent_at) {
                sets.make_set(&existing);
                from_database.insert(existing.clone());
                sets.connect(&own_keys[index], &existing);
            }
        }
    }

    // Step 4: pick a name for each set. A key from the database wins — an
    // existing thread keeps its name, even when an older message joins it
    // later.
    let mut set_names: HashMap<String, String> = HashMap::new();
    for existing in &from_database {
        let root = sets.root(existing);
        set_names
            .entry(root)
            .and_modify(|present| {
                if existing < present {
                    *present = existing.clone();
                }
            })
            .or_insert_with(|| existing.clone());
    }

    // Without a database hit: the message with the earliest time gives the
    // name. That is the root of the thread, and it stays the same when
    // replies arrive later.
    let mut order: Vec<usize> = (0..batch.len()).collect();
    order.sort_by(|left, right| {
        batch[*left]
            .sent_at
            .cmp(&batch[*right].sent_at)
            .then_with(|| own_keys[*left].cmp(&own_keys[*right]))
    });
    for index in order {
        let root = sets.root(&own_keys[index]);
        set_names
            .entry(root)
            .or_insert_with(|| own_keys[index].clone());
    }

    let key: Vec<String> = (0..batch.len())
        .map(|index| {
            let root = sets.root(&own_keys[index]);
            set_names
                .get(&root)
                .cloned()
                .unwrap_or_else(|| own_keys[index].clone())
        })
        .collect();

    let mut merges: Vec<(String, String)> = from_database
        .iter()
        .filter_map(|existing| {
            let root = sets.root(existing);
            let name = set_names.get(&root)?;
            (name != existing).then(|| (existing.clone(), name.clone()))
        })
        .collect();
    merges.sort();

    Grouping { key, merges }
}

pub fn assign(
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: &[String],
    subject: &str,
    known: &impl KnownThreads,
) -> Assignment {
    let batch = [ThreadInput {
        message_id: message_id.map(str::to_owned),
        in_reply_to: in_reply_to.map(str::to_owned),
        references: references.to_vec(),
        subject: subject.to_owned(),
        sent_at: 0,
    }];
    let grouping = group(&batch, known);

    Assignment {
        key: grouping.key[0].clone(),
        merges: grouping
            .merges
            .into_iter()
            .map(|(from, _to)| from)
            .collect(),
    }
}

/// Subject without reply prefixes, lowercased, whitespace collapsed.
///
/// Multiply nested prefixes are the norm, not the exception:
/// `AW: Re: WG: Angebot` arises by itself after three hops through mixed
/// mailboxes.
pub fn normalize_subject(subject: &str) -> String {
    let mut rest = subject.trim();
    loop {
        let length = prefix_len(rest);
        if length == 0 {
            break;
        }
        rest = rest[length..].trim_start();
    }

    rest.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Memory {
        by_id: HashMap<String, String>,
        by_subject: HashMap<String, String>,
    }

    impl KnownThreads for Memory {
        fn by_message_id(&self, message_id: &str) -> Option<String> {
            self.by_id.get(message_id).cloned()
        }

        fn by_subject(&self, subject: &str, _sent_at: i64) -> Option<String> {
            self.by_subject.get(subject).cloned()
        }
    }

    #[test]
    fn a_first_message_starts_a_thread() {
        let assignment = assign(
            Some("<erste@beispiel.example>"),
            None,
            &[],
            "Angebot",
            &Memory::default(),
        );
        assert_eq!(assignment.key, "erste@beispiel.example");
        assert!(assignment.merges.is_empty());
    }

    #[test]
    fn a_reply_lands_in_the_thread_of_the_original() {
        let mut memory = Memory::default();
        memory.by_id.insert(
            "erste@beispiel.example".into(),
            "erste@beispiel.example".into(),
        );

        let assignment = assign(
            Some("<zweite@beispiel.example>"),
            Some("<erste@beispiel.example>"),
            &["<erste@beispiel.example>".into()],
            "Re: Angebot",
            &memory,
        );
        assert_eq!(assignment.key, "erste@beispiel.example");
    }

    #[test]
    fn angle_brackets_must_not_decide() {
        // The same case as above, except one client writes the id with
        // brackets and the other without. Without cleaning, two threads
        // arise, and the cause is invisible.
        let mut memory = Memory::default();
        memory
            .by_id
            .insert("erste@beispiel.example".into(), "G1".into());

        let assignment = assign(None, Some("erste@beispiel.example"), &[], "Re: X", &memory);
        assert_eq!(assignment.key, "G1");
    }

    #[test]
    fn two_threads_in_one_reply_are_merged() {
        let mut memory = Memory::default();
        memory.by_id.insert("a@x".into(), "G1".into());
        memory.by_id.insert("b@x".into(), "G2".into());

        let assignment = assign(
            Some("<c@x>"),
            Some("<b@x>"),
            &["<a@x>".into(), "<b@x>".into()],
            "Re: beides",
            &memory,
        );

        // Which of the two keys survives is NOT decided by In-Reply-To but
        // by a fixed rule (the smaller one wins). That is intentional: "the
        // referenced one wins" gives a different key for the same merge
        // depending on processing order — and every stored thread id (a
        // selection in the UI, a snooze) would then point into nothing.
        assert_eq!(assignment.key, "G1");
        assert_eq!(assignment.merges, vec!["G2".to_owned()]);
    }

    #[test]
    fn order_within_the_batch_changes_nothing() {
        // Exactly the bug that split the thread list: two mails of the same
        // second, and the reply was processed first.
        let first = ThreadInput {
            message_id: Some("<erste@x>".into()),
            in_reply_to: None,
            references: Vec::new(),
            subject: "Angebot".into(),
            sent_at: 1_000,
        };
        let reply = ThreadInput {
            message_id: Some("<zweite@x>".into()),
            in_reply_to: Some("<erste@x>".into()),
            references: vec!["<erste@x>".into()],
            subject: "Re: Angebot".into(),
            sent_at: 1_000,
        };

        let forward = group(&[first.clone(), reply.clone()], &Memory::default());
        let backward = group(&[reply, first], &Memory::default());

        assert_eq!(forward.key[0], forward.key[1], "one thread");
        assert_eq!(backward.key[0], backward.key[1], "one thread backwards too");
        // And the SAME one, not just any.
        assert_eq!(forward.key[0], backward.key[0]);
        assert_eq!(forward.key[0], "erste@x", "the root gives the name");
    }

    #[test]
    fn an_existing_thread_keeps_its_name() {
        // An older message joins later (page 2 is loaded). It must not
        // rename the thread, even though it is the actual root — otherwise
        // the id moves away underneath the UI.
        let mut memory = Memory::default();
        memory.by_id.insert("neu@x".into(), "G9".into());

        let backfilled = ThreadInput {
            message_id: Some("<alt@x>".into()),
            in_reply_to: None,
            references: Vec::new(),
            subject: "Angebot".into(),
            sent_at: 10,
        };
        let reply = ThreadInput {
            message_id: Some("<noch@x>".into()),
            in_reply_to: Some("<neu@x>".into()),
            references: vec!["<alt@x>".into(), "<neu@x>".into()],
            subject: "Re: Angebot".into(),
            sent_at: 20,
        };

        let grouping = group(&[backfilled, reply], &memory);
        assert_eq!(grouping.key[0], "G9");
        assert_eq!(grouping.key[1], "G9");
        assert!(grouping.merges.is_empty());
    }

    #[test]
    fn without_references_the_subject_only_helps_a_reply() {
        let mut memory = Memory::default();
        memory.by_subject.insert("angebot".into(), "G7".into());

        // With prefix: the fallback applies.
        let reply = assign(Some("<neu@x>"), None, &[], "AW: Angebot", &memory);
        assert_eq!(reply.key, "G7");

        // Without prefix: must NOT apply. Otherwise every new mail with the
        // same subject lands in the same thread — with "Rechnung" (invoice)
        // or "Anfrage" (enquiry) a giant tangle.
        let new_one = assign(Some("<neu2@x>"), None, &[], "Angebot", &memory);
        assert_eq!(new_one.key, "neu2@x");
    }

    #[test]
    fn german_and_nested_prefixes() {
        for (raw, expected) in [
            ("Re: Angebot", "angebot"),
            ("AW: Angebot", "angebot"),
            ("WG: AW: Re: Angebot", "angebot"),
            ("Re[2]: Angebot", "angebot"),
            ("Re(3): Angebot", "angebot"),
            ("Antwort: Angebot", "angebot"),
            ("Angebot   für   Pflege", "angebot für pflege"),
            ("", ""),
        ] {
            assert_eq!(normalize_subject(raw), expected, "for \"{raw}\"");
        }
    }

    #[test]
    fn a_prefix_inside_the_text_is_no_prefix() {
        // "Rechnung" starts with "Re" — whoever checks for characters instead
        // of the colon pattern cuts off two letters here.
        assert_eq!(
            normalize_subject("Rechnung 2026-1147"),
            "rechnung 2026-1147"
        );
        assert!(!is_reply("Rechnung 2026-1147"));
    }

    #[test]
    fn without_message_id_the_subject_carries_the_key() {
        let assignment = assign(None, None, &[], "Kontaktformular", &Memory::default());
        assert_eq!(assignment.key, "betreff:kontaktformular");
    }
}
