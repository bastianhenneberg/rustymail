//! Das Absenderbild der Mailliste: Initialen in einem Farbkreis.
//!
//! Im Kern, damit derselbe Absender auf jedem Gerät gleich aussieht. Ohne
//! Netz: Ein Logo oder Foto zu laden verriete nach aussen, von wem man Post
//! bekommt.

use crate::info::Address;

/// Die Schrift im Kreis, als 0xRRGGBB — auf jeder Farbe der Palette.
const FONT: u32 = 0xFFFFFF;

/// Was im Kreis vor einer Zeile steht.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SenderAvatar {
    /// Ein oder zwei Zeichen, gross.
    pub initials: String,
    /// Die Kreisfarbe, 0xRRGGBB. Hängt nur an der Adresse.
    pub color: u32,
    /// Die Schriftfarbe darauf, 0xRRGGBB.
    pub font: u32,
}

impl SenderAvatar {
    /// Die Kreisfarben, als 0xRRGGBB. Alle gleich hell, und zwar genau so, dass
    /// beides geht: weisse Schrift hält 4,5:1, und der Kreis hebt sich von
    /// weissem wie von dunklem Grund ab. Deshalb gilt EINE Palette in jedem
    /// Farbschema, hell und dunkel.
    ///
    /// Reihenfolge und Länge nicht ändern: Sonst bekommt jeder Absender eine
    /// andere Farbe, und Geräte mit verschiedenen Fassungen widersprechen sich.
    pub const PALETTE: [u32; 11] = [
        0xC5496E, 0xC74D3D, 0xB55E06, 0x956F00, 0x617F09, 0x0C864D, 0x0C8283, 0x007CB7, 0x546ED5,
        0x8261CD, 0xA954AE,
    ];

    /// `None`, wenn weder Name noch Adresse einen Buchstaben oder eine Ziffer
    /// hergeben.
    pub(crate) fn from(person: &Address) -> Option<Self> {
        let initials = person
            .name
            .as_deref()
            .and_then(initials_from_name)
            .or_else(|| initial_from_address(&person.address))?;
        Some(Self {
            initials,
            color: color(&person.address),
            font: FONT,
        })
    }

    /// Das Bild für eine Liste von Empfängern: der erste, der man nicht
    /// selbst ist. Nur an sich selbst geschrieben: man selbst.
    pub(crate) fn for_recipients(recipients: &[Address], own_address: &str) -> Option<Self> {
        recipients
            .iter()
            .find(|person| !same_address(&person.address, own_address))
            .or(recipients.first())
            .and_then(Self::from)
    }
}

/// The circle for one person, as the list draws it: for the apps' reading
/// view, where each message shows its own sender.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn sender_avatar(person: Address) -> Option<SenderAvatar> {
    SenderAvatar::from(&person)
}

pub(crate) fn same_address(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

/// „Muster, Max (Vertrieb)“ heisst Max Muster: ohne Zusatz, Vorname vorn.
pub(crate) fn first_name_first(name: &str) -> String {
    let without_suffix = match name.split_once(['(', '[']) {
        Some((front, _)) if front.contains(char::is_alphanumeric) => front,
        _ => name,
    };
    match without_suffix.split_once(',') {
        Some((last_name, first_name)) => format!("{} {}", first_name.trim(), last_name.trim()),
        None => without_suffix.to_owned(),
    }
    .trim()
    .to_owned()
}

/// Erster und letzter Wortanfang. `None`, wenn der Name nichts hergibt oder
/// in Wahrheit eine Adresse ist.
fn initials_from_name(name: &str) -> Option<String> {
    let name = name.trim_matches(|z: char| z.is_whitespace() || z.is_ascii_punctuation());
    if name.contains('@') && !name.contains(char::is_whitespace) {
        return None;
    }
    let starts: Vec<String> = first_name_first(name)
        .split_whitespace()
        .filter_map(word_start)
        .collect();
    // Zahlen nur, wenn es keine Buchstaben gibt: „Agentur 24“ ist „A“.
    let letters: Vec<&String> = starts
        .iter()
        .filter(|start| start.starts_with(char::is_alphabetic))
        .collect();
    match letters.as_slice() {
        [] => starts.first().cloned(),
        [one] => Some((*one).clone()),
        [first, .., last] => Some(format!("{first}{last}")),
    }
}

fn initial_from_address(address: &str) -> Option<String> {
    let address = address.trim();
    let before_at = address.rsplit_once('@').map_or(address, |(front, _)| front);
    word_start(before_at)
}

/// Der erste Buchstabe oder die erste Ziffer eines Wortes, gross. Emoji,
/// Anführungszeichen und andere Zeichen davor zählen nicht.
fn word_start(word: &str) -> Option<String> {
    let mut chars = word.chars().skip_while(|z| !z.is_alphanumeric());
    let first = chars.next()?;
    let mut large = first.to_uppercase();
    let mut start = match (large.next(), large.next()) {
        (Some(one), None) => one.to_string(),
        // „ß“ und Ligaturen würden zu mehreren Zeichen.
        _ => first.to_string(),
    };
    // Zerlegte Umlaute (macOS schreibt „U“ + Trema): Das Zeichen gehört dazu.
    start.extend(chars.take_while(|z| ('\u{300}'..='\u{36F}').contains(z)));
    Some(start)
}

/// FNV-1a über die kleingeschriebene Adresse. Von Hand, weil `DefaultHasher`
/// zwischen Rust-Fassungen anders rechnen darf: Nach einem Update sähe jeder
/// Absender anders aus.
fn color(address: &str) -> u32 {
    let hash = address
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |value, byte| {
            (value ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    SenderAvatar::PALETTE[(hash % SenderAvatar::PALETTE.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: Option<&str>, address: &str) -> Address {
        Address {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        }
    }

    fn initials(name: Option<&str>, address: &str) -> Option<String> {
        SenderAvatar::from(&person(name, address)).map(|image| image.initials)
    }

    #[test]
    fn initials_from_the_name() {
        for (name, expected) in [
            ("Max Muster", "MM"),
            ("Lena", "L"),
            ("lena sommer", "LS"),
            ("Anna Maria von der Heide", "AH"),
            ("Özlem Ünal", "ÖÜ"),
            ("Émile Zola", "ÉZ"),
            ("U\u{308}mit Kaya", "U\u{308}K"),
            ("Иван Петров", "ИП"),
            ("山田 太郎", "山太"),
            ("ßonderling", "ß"),
            ("Muster, Max", "MM"),
            ("Sommer, Lena", "LS"),
            ("Muster,", "M"),
            ("\"Sommer, Lena\"", "LS"),
            ("'Lena Sommer'", "LS"),
            ("„Lena Sommer“", "LS"),
            ("Lena Sommer (Vertrieb)", "LS"),
            ("(Vertrieb)", "V"),
            ("Karl-Heinz Lang", "KL"),
            ("GitHub", "G"),
            ("Agentur 24", "A"),
            ("1&1", "1"),
            ("24 7", "2"),
            ("🎉 Party Laden", "PL"),
            ("Laden 🎉", "L"),
            ("  Lena \t Sommer  ", "LS"),
        ] {
            assert_eq!(
                initials(Some(name), "x@beispiel.de").as_deref(),
                Some(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn without_a_usable_name_the_address_counts() {
        for name in [
            None,
            Some(""),
            Some("  "),
            Some("🎉"),
            Some("\"\""),
            Some("wer@anders.de"),
        ] {
            assert_eq!(
                initials(name, "info@beispiel.de").as_deref(),
                Some("I"),
                "{name:?}"
            );
        }
        assert_eq!(initials(None, "_4711@x.de").as_deref(), Some("4"));
        assert_eq!(initials(None, "@x.de"), None);
        assert_eq!(initials(Some("🎉"), ""), None);
    }

    /// Feste Werte: Ändert sich einer, sieht nach dem Update jeder Absender
    /// anders aus als auf dem Gerät daneben.
    #[test]
    fn color_depends_only_on_the_address_and_stays() {
        assert_eq!(color("lena@beispiel.de"), color(" Lena@Beispiel.DE "));
        let with = |name| SenderAvatar::from(&person(Some(name), "lena@beispiel.de")).unwrap();
        assert_eq!(with("Lena Sommer").color, with("Sommer, L.").color);
        let measured = ["info@beispiel.de", "lena@beispiel.de", "max@beispiel.de"].map(color);
        assert_eq!(measured, [0x8261CD, 0x007CB7, 0x0C864D]);
    }

    #[test]
    fn colors_are_evenly_distributed() {
        // Übliche Postfachnamen bei vielen Firmen, nicht zufällige Zeichen.
        let names = ["info", "kontakt", "buchhaltung", "max.muster", "noreply"];
        let mut count = std::collections::HashMap::new();
        for company in 0..1_000 {
            for name in names {
                *count
                    .entry(color(&format!("{name}@firma{company}.de")))
                    .or_insert(0_u32) += 1;
            }
        }
        let expected = 5_000.0 / SenderAvatar::PALETTE.len() as f64;
        for color in SenderAvatar::PALETTE {
            let share = f64::from(count.get(&color).copied().unwrap_or(0)) / expected;
            println!("{color:06X}: {share:.2}");
            assert!((0.8..1.2).contains(&share), "{color:06X}: {share:.2}");
        }
    }

    fn contrast(one: u32, other: u32) -> f64 {
        let luminance = |color: u32| {
            let linear = |position: u32| {
                let value = f64::from((color >> position) & 0xFF) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        };
        let (a, b) = (luminance(one), luminance(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// WCAG AA für die Schrift. Sie steht im Kreis, nie auf dem Grund
    /// dahinter — die Zahl gilt deshalb in jedem Farbschema.
    #[test]
    fn every_color_keeps_the_contrast_to_the_text() {
        for color in SenderAvatar::PALETTE {
            let value = contrast(FONT, color);
            println!("{color:06X}: {value:.2}");
            assert!(value >= 4.5, "{color:06X}: {value:.2}");
        }
        // Gegenprobe: Die Rechnung kann auch Nein sagen (Weiss auf Honig).
        assert!(contrast(FONT, 0xFABE00) < 4.5);
    }

    #[test]
    fn the_first_foreign_recipient_counts() {
        let me = person(Some("Ich Selbst"), "ich@beispiel.de");
        let eva = person(Some("Eva Klein"), "eva@beispiel.de");
        let image = |to: &[Address]| {
            SenderAvatar::for_recipients(to, "ICH@beispiel.de").map(|image| image.initials)
        };
        assert_eq!(image(&[me.clone(), eva]).as_deref(), Some("EK"));
        assert_eq!(image(&[me]).as_deref(), Some("IS"), "Notiz an sich selbst");
        assert_eq!(image(&[]), None);
    }

    mod in_mailbox {
        use super::super::*;
        use crate::core::Core;
        use crate::error::Result;
        use crate::{CoreConfig, Event, EventListener, Keyring};
        use std::sync::Arc;

        struct Fake;

        impl Keyring for Fake {
            fn read(&self, _id: String) -> Result<Option<String>> {
                Ok(None)
            }
            fn write(&self, _id: String, _secret: String) -> Result<()> {
                Ok(())
            }
            fn delete(&self, _id: String) -> Result<()> {
                Ok(())
            }
        }

        impl EventListener for Fake {
            fn on_event(&self, _event: Event) {}
        }

        fn mailbox() -> (Arc<Core>, tempfile::TempDir) {
            let dir = tempfile::tempdir().expect("Verzeichnis");
            let core = Core::new(
                CoreConfig {
                    data_dir: dir.path().to_string_lossy().into_owned(),
                },
                Arc::new(Fake),
                Arc::new(Fake),
            )
            .expect("Kern");
            {
                let store = core.store().expect("Speicher");
                store
                    .write_account(&mail_store::AccountRow {
                        id: "k1".into(),
                        label: "Ich".into(),
                        address: "ich@beispiel.de".into(),
                        protocol: "imap".into(),
                        server_access_json: None,
                        keyring_id: None,
                        last_checked_at: None,
                        health: None,
                        sender_name: None,
                    })
                    .expect("Konto");
                for path in ["INBOX", "Sent"] {
                    store
                        .save_folder(&format!("k1/{path}"), "k1", path, '/')
                        .expect("Ordner");
                }
            }
            core.new_mail_ledger.save_sent("k1", "k1/Sent");
            (core, dir)
        }

        /// `am` ist zugleich die Kennung.
        fn mail(
            core: &Core,
            path: &str,
            thread: &str,
            at: i64,
            from: (&str, &str),
            to: Option<&str>,
        ) {
            let id = format!("k1/{path}/{at}");
            let mut store = core.store().expect("Speicher");
            store
                .write_messages(&[mail_store::MessageRow {
                    id: id.clone(),
                    account_id: "k1".into(),
                    folder_id: format!("k1/{path}"),
                    server_id: at.to_string(),
                    message_id: Some(format!("{at}@beispiel.de")),
                    thread_key: thread.into(),
                    subject: "Angebot".into(),
                    subject_normalized: "angebot".into(),
                    from_name: Some(from.0.into()),
                    from_address: from.1.into(),
                    sent_at: at,
                    size: 1,
                    flags: String::new(),
                    seen: true,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                }])
                .expect("Nachricht");
            if let Some(to) = to {
                let raw = format!(
                    "From: {}\r\nTo: {to}\r\nSubject: Angebot\r\n\r\nHallo\r\n",
                    from.1
                );
                store
                    .write_body(&id, None, None, raw.as_bytes())
                    .expect("Körper");
            }
        }

        async fn row(core: &Core, path: &str) -> crate::ThreadSummary {
            let page = core
                .threads(format!("k1/{path}"), None, 10)
                .await
                .expect("Liste");
            assert_eq!(page.rows.len(), 1);
            page.rows[0].clone()
        }

        async fn image(core: &Core, path: &str) -> Option<SenderAvatar> {
            row(core, path).await.sender_avatar
        }

        async fn who(core: &Core, path: &str) -> String {
            row(core, path).await.participants.join(", ")
        }

        const ME: (&str, &str) = ("Ich Selbst", "Ich@beispiel.de");
        const LENA: (&str, &str) = ("Lena Sommer", "lena@beispiel.de");
        const MAX: (&str, &str) = ("Muster, Max", "max@beispiel.de");

        #[tokio::test]
        async fn the_last_foreign_sender_heads_the_thread() {
            let (core, _folder) = mailbox();
            mail(&core, "INBOX", "t", 1, LENA, None);
            mail(&core, "INBOX", "t", 2, MAX, None);
            mail(&core, "INBOX", "t", 3, ME, Some("lena@beispiel.de"));
            let image = image(&core, "INBOX").await.expect("Bild");
            assert_eq!(image.initials, "MM");
            assert_eq!(image.color, color("max@beispiel.de"));

            let hits = core
                .search("k1".into(), "Angebot".into(), 10)
                .await
                .expect("Suche");
            assert_eq!(hits.hits[0].row.sender_avatar, Some(image));
        }

        #[tokio::test]
        async fn in_sent_the_recipient_is_shown() {
            let (core, _folder) = mailbox();
            // Unter einer Zweitadresse verschickt: auch das ist man selbst.
            let second = ("Ich Selbst", "vertrieb@beispiel.de");
            mail(
                &core,
                "Sent",
                "t",
                1,
                second,
                Some("\"Sommer, Lena\" <lena@beispiel.de>"),
            );
            let image = image(&core, "Sent").await.expect("Bild");
            assert_eq!(image.initials, "LS");
            assert_eq!(image.color, color("lena@beispiel.de"));
        }

        /// Bis #11648 hat der Abgleich den Namen nicht abgelegt. Diese Mails
        /// kommen nicht noch einmal; ihr Name steht nur in der Rohfassung.
        #[tokio::test]
        async fn contents_without_name_take_it_from_the_raw_message() {
            let (core, _folder) = mailbox();
            mail(&core, "INBOX", "t", 1, LENA, None);
            let store = |command: &dyn Fn(&mut mail_store::Store)| {
                command(&mut core.store().expect("Speicher"))
            };
            store(&|store| {
                store
                    .connection()
                    .execute("UPDATE nachrichten SET von_name = NULL", [])
                    .expect("alter Bestand");
            });
            assert_eq!(image(&core, "INBOX").await.expect("Bild").initials, "L");
            store(&|store| {
                store
                    .write_body(
                        "k1/INBOX/1",
                        None,
                        None,
                        b"From: \"Sommer, Lena\" <Lena@beispiel.de>\r\n\r\nHallo\r\n",
                    )
                    .expect("Körper");
            });
            assert_eq!(image(&core, "INBOX").await.expect("Bild").initials, "LS");
        }

        /// Der Letzte steht vorn: zu ihm gehört der Kreis. Man selbst kommt
        /// nie vor, auch nicht in anderer Schreibweise der Adresse.
        #[tokio::test]
        async fn the_row_shows_the_names_of_the_others() {
            let (core, _folder) = mailbox();
            mail(&core, "INBOX", "t", 1, LENA, None);
            assert_eq!(who(&core, "INBOX").await, "Lena Sommer");
            mail(&core, "INBOX", "t", 2, ME, Some("lena@beispiel.de"));
            assert_eq!(who(&core, "INBOX").await, "Lena Sommer");
            mail(&core, "INBOX", "t", 3, MAX, None);
            assert_eq!(who(&core, "INBOX").await, "Max Muster, Lena S.");
            // Noch eine von Lena: Sie rückt vor und steht nicht doppelt da.
            mail(
                &core,
                "INBOX",
                "t",
                4,
                ("Lena Sommer", "Lena@beispiel.de"),
                None,
            );
            assert_eq!(who(&core, "INBOX").await, "Lena Sommer, Max M.");
            assert_eq!(image(&core, "INBOX").await.expect("Bild").initials, "LS");

            let hits = core
                .search("k1".into(), "Angebot".into(), 10)
                .await
                .expect("Suche");
            assert_eq!(hits.hits[0].row.participants, ["Lena Sommer", "Max M."]);
        }

        #[tokio::test]
        async fn sent_mail_names_the_recipient() {
            for (to, expected) in [
                ("Eva Klein <eva@beispiel.de>", "An: Eva Klein"),
                ("eva@beispiel.de", "An: eva@beispiel.de"),
                (
                    "ich@beispiel.de, Eva Klein <eva@beispiel.de>, Max Muster <max@beispiel.de>",
                    "An: Eva Klein, Max M.",
                ),
                ("Ich Selbst <ich@beispiel.de>", "An: mich"),
                ("", "(ohne Empfänger)"),
            ] {
                let (core, _folder) = mailbox();
                mail(&core, "Sent", "t", 1, ME, Some(to));
                assert_eq!(who(&core, "Sent").await, expected, "{to}");
            }
        }

        /// Alter Bestand, dessen Rohfassung nie geholt wurde: Genannt wird,
        /// wer im Gespräch geschrieben hat, nie man selbst.
        #[tokio::test]
        async fn without_a_known_recipient_the_one_from_the_thread_is_shown() {
            let (core, _folder) = mailbox();
            mail(&core, "Sent", "t", 2, ME, None);
            assert_eq!(who(&core, "Sent").await, "An: …");
            mail(&core, "INBOX", "t", 1, LENA, None);
            assert_eq!(who(&core, "Sent").await, "An: Lena Sommer");
        }

        /// Nachgetragen wird stapelweise, und danach kommt die Liste ohne
        /// Rohfassung aus: Hier ist sie weg, Namen und Bild stehen noch da.
        #[tokio::test]
        async fn contents_get_recipients_and_names_from_the_raw_message() {
            let (core, _folder) = mailbox();
            mail(
                &core,
                "Sent",
                "s",
                1,
                ME,
                Some("Eva Klein <eva@beispiel.de>"),
            );
            mail(
                &core,
                "Sent",
                "s",
                2,
                ME,
                Some("\"Muster, Max\" <max@beispiel.de>"),
            );
            mail(&core, "INBOX", "t", 3, LENA, Some("ich@beispiel.de"));
            let command = |sql: &str| {
                let store = core.store().expect("Speicher");
                store.connection().execute(sql, []).expect(sql);
            };
            command(
                "UPDATE koerper SET roh = CAST('From: \"Sommer, Lena\" <lena@beispiel.de>' AS BLOB)
                 WHERE nachricht_id = 'k1/INBOX/3'",
            );
            command("UPDATE nachrichten SET von_name = NULL");
            assert_eq!(who(&core, "Sent").await, "An: Muster, Max", "auch vorher");

            assert_eq!(core.fill_in_recipients(2).expect("nachtragen"), 2);
            assert_eq!(core.fill_in_recipients(2).expect("nachtragen"), 1);
            assert_eq!(core.fill_in_recipients(2).expect("nachtragen"), 0);
            command("UPDATE koerper SET roh = NULL");
            assert_eq!(who(&core, "Sent").await, "An: Muster, Max");
            assert_eq!(image(&core, "Sent").await.expect("Bild").initials, "MM");
            assert_eq!(who(&core, "INBOX").await, "Sommer, Lena");
        }

        /// Was die Bilder kosten, in „Gesendet“ und in einem Eingang aus der
        /// Zeit ohne abgelegte Namen: je 1.200 Gespräche, jede zehnte Mail mit
        /// 3 MB Anhang. `cargo test -p mail-core --lib
        /// ladezeit -- --ignored --nocapture`
        #[tokio::test]
        #[ignore = "Messung, kein Urteil"]
        async fn load_time_of_the_list() {
            let (core, _folder) = mailbox();
            let attachment = "QUJD".repeat(750_000);
            for (folder, path) in ["Sent", "INBOX"].into_iter().enumerate() {
                for at in 1..=1_200 {
                    let customer = (
                        format!("Kunde Nummer{at}"),
                        format!("kunde{at}@beispiel.de"),
                    );
                    let customer = (customer.0.as_str(), customer.1.as_str());
                    let (from, to) = if folder == 0 {
                        (ME, customer)
                    } else {
                        (customer, ME)
                    };
                    let to = format!("{} <{}>", to.0, to.1);
                    mail(&core, path, &format!("{path}{at}"), at, from, Some(&to));
                    let extra = if at % 10 == 0 {
                        attachment.as_str()
                    } else {
                        "Hallo"
                    };
                    let raw = format!("From: {} <{}>\r\nTo: {to}\r\n\r\n{extra}", from.0, from.1);
                    core.store()
                        .expect("Speicher")
                        .write_body(&format!("k1/{path}/{at}"), None, None, raw.as_bytes())
                        .expect("Körper");
                }
            }
            core.store()
                .expect("Speicher")
                .connection()
                .execute("UPDATE nachrichten SET von_name = NULL", [])
                .expect("alter Bestand");
            for (state, path, count) in ["vor", "nach"].into_iter().flat_map(|state| {
                ["Sent", "INBOX"]
                    .into_iter()
                    .flat_map(move |path| [50, 100, 1_200].map(|count| (state, path, count)))
            }) {
                if state == "nach" {
                    let start = std::time::Instant::now();
                    let mut total = 0;
                    while let Ok(count @ 1..) = core.fill_in_recipients(200) {
                        total += count;
                    }
                    if total > 0 {
                        println!("{total} nachgetragen in {:?}", start.elapsed());
                    }
                }
                let folder_id = format!("k1/{path}");
                let (mut without, mut with) = (Vec::new(), Vec::new());
                for _ in 0..15 {
                    let start = std::time::Instant::now();
                    let rows = core
                        .store()
                        .expect("Speicher")
                        .threads(&folder_id, None, count);
                    without.push(start.elapsed());
                    assert_eq!(rows.expect("Liste").len(), count as usize);

                    let start = std::time::Instant::now();
                    let page = core.threads(folder_id.clone(), None, count).await;
                    with.push(start.elapsed());
                    let rows = page.expect("Liste").rows;
                    assert!(rows.iter().all(|row| {
                        row.sender_avatar
                            .as_ref()
                            .is_some_and(|image| image.initials == "KN")
                    }));
                }
                without.sort();
                with.sort();
                println!(
                    "{state} dem Nachtragen, {path}, {count} Zeilen: ohne Bilder {:?}, mit {:?}",
                    without[7], with[7]
                );
            }
        }

        /// Vor dem Vorladen sind die Empfänger unbekannt. Dann nie die
        /// eigenen Initialen, sondern der andere im Gespräch oder nichts.
        #[tokio::test]
        async fn without_a_raw_message_sent_never_shows_the_own_initials() {
            let (core, _folder) = mailbox();
            mail(&core, "Sent", "t", 2, ME, None);
            assert_eq!(image(&core, "Sent").await, None);
            mail(&core, "INBOX", "t", 1, LENA, None);
            assert_eq!(image(&core, "Sent").await.expect("Bild").initials, "LS");
        }
    }

    /// The exported form gives the same circle as the list.
    #[test]
    fn sender_avatar_matches_the_list() {
        let jana = person(Some("Jana Albrecht"), "jana@beispiel.de");
        assert_eq!(sender_avatar(jana.clone()), SenderAvatar::from(&jana));
        assert_eq!(
            sender_avatar(jana).map(|image| image.initials).as_deref(),
            Some("JA")
        );
    }
}
