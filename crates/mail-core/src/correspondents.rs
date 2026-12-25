//! Who a thread is with: the circle and the names of a list row. Both from
//! one source, so that an image never stands next to someone else's name.

use crate::compose;
use crate::core::{Core, store_error};
use crate::error::Result;
use crate::info::{Address, SearchHit};
use crate::sender_avatar::{SenderAvatar, first_name_first, same_address};

pub(crate) struct Correspondent {
    pub image: Option<SenderAvatar>,
    /// For `ThreadSummary::participants`, never oneself.
    pub names: Vec<String>,
}

/// Stands before the recipients where oneself is the sender.
pub(crate) fn to_prefix() -> &'static str {
    mail_texts::to_prefix()
}

/// Whose folder it is — for the names of many threads at once.
pub(crate) struct FolderOwner {
    own: String,
    sent: bool,
}

impl FolderOwner {
    /// The same names as `Core::correspondents`, from the messages of a
    /// thread in this folder, newest first. `None` if the recipient is not
    /// stored there.
    pub(crate) fn names(&self, mails: &[&mail_store::SenderInfo]) -> Option<Vec<String>> {
        if !self.sent {
            let mut others: Vec<Address> = Vec::new();
            for mail in mails {
                if others.len() == MAX_SENDERS {
                    break;
                }
                let address = &mail.from_address;
                if !address.trim().is_empty()
                    && !same_address(address, &self.own)
                    && !others
                        .iter()
                        .any(|present| same_address(&present.address, address))
                {
                    others.push(Address {
                        name: mail.from_name.clone(),
                        address: address.clone(),
                    });
                }
            }
            if !others.is_empty() {
                return Some(short_names(&others));
            }
        }
        let (to, cc) = from_json(mails.first()?.recipients.as_deref()?)?;
        Some(vec![to_whom(&to, &cc, &self.own)])
    }
}

/// Like `Store::other_senders`.
const MAX_SENDERS: usize = 10;

impl Core {
    pub(crate) fn folder_owner(&self, folder_id: &str) -> Result<FolderOwner> {
        let (account_id, _) = crate::core::parse(folder_id)?;
        let account = self.store()?.account(&account_id).map_err(store_error)?;
        Ok(FolderOwner {
            own: account.map(|account| account.address).unwrap_or_default(),
            sent: self.new_mail_ledger.sent(&account_id).as_deref() == Some(folder_id),
        })
    }

    /// The correspondent of a thread in a folder: the foreign senders, the
    /// last one first. If only oneself wrote there, the recipients — in
    /// "Gesendet" always those, even when the mail went out under a second
    /// address.
    ///
    /// The sync stores the recipients. For contents from before version 11
    /// they are in the raw message, or they are not known.
    pub(crate) fn correspondents(&self, folder_id: &str, thread_id: &str) -> Result<Correspondent> {
        let (account_id, _) = crate::core::parse(folder_id)?;
        let store = self.store()?;
        let own = store
            .account(&account_id)
            .map_err(store_error)?
            .map(|account| account.address)
            .unwrap_or_default();
        let others = |folder_id: Option<&str>| -> Result<Vec<Address>> {
            Ok(store
                .other_senders(&account_id, folder_id, thread_id, &own)
                .map_err(store_error)?
                .into_iter()
                .map(sender)
                .collect())
        };

        let sent = self.new_mail_ledger.sent(&account_id).as_deref() == Some(folder_id);
        if !sent {
            let people = others(Some(folder_id))?;
            if let Some(last) = people.first() {
                return Ok(Correspondent {
                    image: SenderAvatar::from(last),
                    names: short_names(&people),
                });
            }
        }
        let row = store
            .recipients_of_newest(folder_id, thread_id)
            .map_err(store_error)?;
        let known = row.recipients.as_deref().and_then(from_json).or_else(|| {
            let (_, to, cc) = compose::participants(&row.header?)?;
            Some((to, cc))
        });
        if let Some((to, cc)) = known {
            return Ok(Correspondent {
                names: vec![to_whom(&to, &cc, &own)],
                image: SenderAvatar::for_recipients(&[to, cc].concat(), &own),
            });
        }
        // Old contents whose raw message was never fetched. Most likely the
        // mail went to whoever wrote last in the thread.
        let last = others(None)?.into_iter().next();
        Ok(Correspondent {
            image: last.as_ref().and_then(SenderAvatar::from),
            names: vec![match &last {
                Some(person) => format!("{}{}", to_prefix(), display_name(person)),
                None => format!("{}…", to_prefix()),
            }],
        })
    }

    /// Fills in recipients and sender names for at most `count` messages from
    /// before version 11, from the stored raw message. 0 means: done.
    pub(crate) fn fill_in_recipients(&self, count: u32) -> Result<u32> {
        let pending = self
            .store()?
            .without_recipients(count)
            .map_err(store_error)?;
        // Parsing happens without the lock, writing in one go.
        let done: Vec<_> = pending
            .iter()
            .map(|(id, from, raw)| (id, from_header(from, raw)))
            .collect();
        let store = self.store()?;
        for (id, (recipients, from_name)) in &done {
            store
                .fill_in_recipients(id, recipients, from_name.as_deref())
                .map_err(store_error)?;
        }
        Ok(done.len() as u32)
    }

    /// Sets images, names, "answered" and the count including "Gesendet" on
    /// search hits.
    pub(crate) fn with_correspondents(&self, mut hits: Vec<SearchHit>) -> Result<Vec<SearchHit>> {
        for hit in &mut hits {
            let correspondents = self.correspondents(&hit.folder_id, &hit.row.thread_id)?;
            hit.row.sender_avatar = correspondents.image;
            hit.row.participants = correspondents.names;
            hit.row.answered = self.is_answered(&hit.folder_id, &hit.row.thread_id)?;
            hit.row.count =
                self.count_with_sent(&hit.folder_id, &hit.row.thread_id, hit.row.count)?;
        }
        Ok(hits)
    }
}

/// No one stores more recipients: a row shows a few names, and a circular to
/// a thousand people should not slow the list down.
const MAX_RECIPIENTS: usize = 20;

/// To and Cc for the column `recipients` (`schema/011_empfaenger.sql`).
pub(crate) fn as_json(to: &[Address], cc: &[Address]) -> String {
    let list = |people: &[Address]| -> Vec<(Option<String>, String)> {
        people
            .iter()
            .take(MAX_RECIPIENTS)
            .map(|person| (person.name.clone(), person.address.clone()))
            .collect()
    };
    serde_json::json!([list(to), list(cc)]).to_string()
}

fn from_json(json: &str) -> Option<(Vec<Address>, Vec<Address>)> {
    type List = Vec<(Option<String>, String)>;
    let (to, cc): (List, List) = serde_json::from_str(json).ok()?;
    let addresses = |list: List| {
        list.into_iter()
            .map(|(name, address)| Address { name, address })
            .collect()
    };
    Some((addresses(to), addresses(cc)))
}

pub(crate) fn addresses(addresses: &[mail_proto::Address]) -> Vec<Address> {
    addresses
        .iter()
        .map(|person| Address {
            name: person.name.clone(),
            address: person.address.clone(),
        })
        .collect()
}

/// Recipients (as JSON) and sender name from a raw message. If it cannot be
/// read, it has none — otherwise it would come back on every fill-in.
pub(crate) fn from_header(from_address: &str, raw: &[u8]) -> (String, Option<String>) {
    let (from, to, cc) = compose::participants(raw).unwrap_or_default();
    let from_name = from
        .filter(|from| same_address(&from.address, from_address))
        .and_then(|from| from.name)
        .filter(|name| !name.trim().is_empty());
    (as_json(&to, &cc), from_name)
}

/// The sender of a stored message; the name, if need be, from its raw
/// message.
fn sender(row: mail_store::SenderRow) -> Address {
    let name = row
        .name
        .or_else(|| from_header(&row.address, &row.header?).1);
    Address {
        name,
        address: row.address,
    }
}

/// "An: Eva Klein". Whoever is only in Cc counts only when no one else
/// foreign is there.
fn to_whom(to: &[Address], cc: &[Address], own_address: &str) -> String {
    let others = |list: &[Address]| -> Vec<Address> {
        list.iter()
            .filter(|person| !same_address(&person.address, own_address))
            .cloned()
            .collect()
    };
    let recipients = [to, cc]
        .into_iter()
        .map(others)
        .find(|list| !list.is_empty());
    match recipients {
        Some(list) => format!("{}{}", to_prefix(), short_names(&list).join(", ")),
        None if to.is_empty() && cc.is_empty() => mail_texts::no_recipient().to_owned(),
        None => mail_texts::to_me().to_owned(),
    }
}

/// The names, as short as their number demands: one in full, two as "Eva
/// Klein, Max M.", from three on only first names. By the number and not by
/// the width — the core does not know that, and this way everywhere shows
/// the same.
fn short_names(people: &[Address]) -> Vec<String> {
    // The same person under two addresses appears only once.
    let mut once: Vec<&Address> = Vec::new();
    for person in people {
        let name = full_name(person).to_lowercase();
        if !once
            .iter()
            .any(|present| full_name(present).to_lowercase() == name)
        {
            once.push(person);
        }
    }
    match once.as_slice() {
        // Alone, as the name stands in the mail, even "Muster, Max".
        [one] => vec![display_name(one)],
        [first, second] => vec![full_name(first), with_initial(second)],
        many => {
            let first_names: Vec<String> = many.iter().map(|person| first_name(person)).collect();
            many.iter()
                .zip(&first_names)
                .map(|(person, first_name)| {
                    // Two Lenas: then "Lena S." after all.
                    if first_names
                        .iter()
                        .filter(|other| *other == first_name)
                        .count()
                        > 1
                    {
                        with_initial(person)
                    } else {
                        first_name.clone()
                    }
                })
                .collect()
        }
    }
}

/// The display name, if it is of any use.
fn name(person: &Address) -> Option<&str> {
    let name = person.name.as_deref()?.trim_matches(|z: char| {
        z.is_whitespace() || matches!(z, '"' | '\'' | '„' | '“' | '”' | '‚' | '‘' | '’') // i18n: keep — quotation marks
    });
    name.contains(char::is_alphanumeric).then_some(name)
}

pub(crate) fn display_name(person: &Address) -> String {
    name(person).unwrap_or(&person.address).to_owned()
}

/// The name for a list: a comma in it would look like two people.
fn full_name(person: &Address) -> String {
    name(person).map_or_else(|| person.address.trim().to_owned(), first_name_first)
}

/// First name and last name, or `None` where nothing can sensibly be
/// shortened: an address, a single word, "Agentur 24", "Stadtwerke GmbH".
fn parsed(person: &Address) -> Option<(String, String)> {
    let name = first_name_first(name(person)?);
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|word| word.contains(char::is_alphanumeric))
        .collect();
    let (last_name, before) = words.split_last()?;
    let company = !last_name.starts_with(char::is_alphabetic)
        || last_name.chars().filter(|z| z.is_uppercase()).count() > 1;
    // "Dr." and "Prof." are not first names.
    let first_name = before.iter().find(|word| !word.ends_with('.'))?;
    (!company).then(|| ((*first_name).to_owned(), (*last_name).to_owned()))
}

/// "Max M."
fn with_initial(person: &Address) -> String {
    match parsed(person) {
        Some((first_name, last_name)) => {
            let start: String = last_name.chars().take(1).collect();
            format!("{first_name} {start}.")
        }
        None => full_name(person),
    }
}

fn first_name(person: &Address) -> String {
    parsed(person).map_or_else(|| full_name(person), |(first_name, _)| first_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(names: &[&str]) -> String {
        let people: Vec<Address> = names
            .iter()
            .enumerate()
            .map(|(position, name)| Address {
                name: (!name.contains('@')).then(|| (*name).to_owned()),
                address: if name.contains('@') {
                    (*name).to_owned()
                } else {
                    format!("p{position}@beispiel.example")
                },
            })
            .collect();
        short_names(&people).join(", ")
    }

    #[test]
    fn one_is_shown_with_full_name() {
        for (name, expected) in [
            ("Eva Klein", "Eva Klein"),
            ("Muster, Max", "Muster, Max"),
            ("\"Eva Klein\"", "Eva Klein"),
            ("Karl-Heinz Lang (Vertrieb)", "Karl-Heinz Lang (Vertrieb)"),
            ("🎉 Party Laden", "🎉 Party Laden"),
            ("info@beispiel.example", "info@beispiel.example"),
        ] {
            assert_eq!(row(&[name]), expected);
        }
        for empty in ["", "  ", "🎉", "\"\""] {
            assert_eq!(row(&[empty]), "p0@beispiel.example", "{empty:?}");
        }
    }

    #[test]
    fn two_shorten_the_second() {
        for (second, expected) in [
            ("Max Muster", "Max M."),
            ("Muster, Max", "Max M."),
            ("Özlem Ünal", "Özlem Ü."),
            ("Karl-Heinz Lang (Vertrieb)", "Karl-Heinz L."),
            ("Dr. Max Muster", "Max M."),
            ("J. R. Tolkien", "J. R. Tolkien"),
            ("GitHub", "GitHub"),
            ("Agentur 24", "Agentur 24"),
            ("Stadtwerke Musterstadt GmbH", "Stadtwerke Musterstadt GmbH"),
            ("info@beispiel.example", "info@beispiel.example"),
        ] {
            assert_eq!(
                row(&["Eva Klein", second]),
                format!("Eva Klein, {expected}")
            );
        }
        assert_eq!(row(&["Klein, Eva", "Max Muster"]), "Eva Klein, Max M.");
        assert_eq!(
            row(&["Eva Klein", "Klein, Eva"]),
            "Eva Klein",
            "two addresses"
        );
    }

    #[test]
    fn from_three_only_first_names() {
        assert_eq!(
            row(&["Eva Klein", "Muster, Max", "GitHub", "info@x.example"]),
            "Eva, Max, GitHub, info@x.example"
        );
        assert_eq!(
            row(&["Lena Sommer", "Max Muster", "Lena Berg"]),
            "Lena S., Max, Lena B."
        );
    }

    #[test]
    fn recipients_survive_storage() {
        let person = |name: Option<&str>, address: &str| Address {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        };
        let to = vec![
            person(Some("\"Ünal\", Özlem"), "o@b.example"),
            person(None, "a@b.example"),
        ];
        let cc = vec![person(Some("Max"), "m@b.example")];
        let json = as_json(&to, &cc);
        let back = from_json(&json).expect("readable");
        let pairs = |list: &[Address]| -> Vec<_> {
            list.iter()
                .map(|p| (p.name.clone(), p.address.clone()))
                .collect()
        };
        assert_eq!(pairs(&back.0), pairs(&to));
        assert_eq!(pairs(&back.1), pairs(&cc));
        assert_eq!(as_json(&[], &[]), "[[],[]]");
        assert!(from_json("kaputt").is_none());
        let many = vec![person(None, "a@b.example"); 1_000];
        assert_eq!(
            from_json(&as_json(&many, &[])).expect("readable").0.len(),
            20
        );
    }

    #[test]
    fn cc_counts_only_without_other_recipients() {
        let person = |name: &str| Address {
            name: Some(name.to_owned()),
            address: format!("{}@beispiel.example", name.to_lowercase()),
        };
        let (me, eva, max) = (person("Ich"), person("Eva"), person("Max"));
        let to = |to: &[&Address], cc: &[&Address]| {
            let list = |from: &[&Address]| from.iter().map(|p| (*p).clone()).collect::<Vec<_>>();
            to_whom(&list(to), &list(cc), "ICH@beispiel.example")
        };
        assert_eq!(to(&[&me, &eva], &[&max]), "An: Eva");
        assert_eq!(to(&[&me], &[&max]), "An: Max");
        assert_eq!(to(&[&me], &[]), "An: mich");
    }
}
