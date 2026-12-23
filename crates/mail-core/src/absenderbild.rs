//! Das Absenderbild der Mailliste: Initialen in einem Farbkreis.
//!
//! Im Kern, damit derselbe Absender auf jedem Gerät gleich aussieht. Ohne
//! Netz: Ein Logo oder Foto zu laden verriete nach aussen, von wem man Post
//! bekommt.

use crate::ansicht::Adresse;

/// Die Schrift im Kreis, als 0xRRGGBB — auf jeder Farbe der Palette.
const SCHRIFT: u32 = 0xFFFFFF;

/// Was im Kreis vor einer Zeile steht.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Absenderbild {
    /// Ein oder zwei Zeichen, gross.
    pub initialen: String,
    /// Die Kreisfarbe, 0xRRGGBB. Hängt nur an der Adresse.
    pub farbe: u32,
    /// Die Schriftfarbe darauf, 0xRRGGBB.
    pub schrift: u32,
}

impl Absenderbild {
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
    pub(crate) fn von(person: &Adresse) -> Option<Self> {
        let initialen = person
            .name
            .as_deref()
            .and_then(initialen_aus_name)
            .or_else(|| initiale_aus_adresse(&person.adresse))?;
        Some(Self {
            initialen,
            farbe: farbe(&person.adresse),
            schrift: SCHRIFT,
        })
    }

    /// Das Bild für eine Liste von Empfängern: der erste, der man nicht
    /// selbst ist. Nur an sich selbst geschrieben: man selbst.
    pub(crate) fn fuer_empfaenger(empfaenger: &[Adresse], eigene_adresse: &str) -> Option<Self> {
        empfaenger
            .iter()
            .find(|person| !gleiche_adresse(&person.adresse, eigene_adresse))
            .or(empfaenger.first())
            .and_then(Self::von)
    }
}

/// The circle for one person, as the list draws it: for the apps' reading
/// view, where each message shows its own sender.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn sender_avatar(person: Adresse) -> Option<Absenderbild> {
    Absenderbild::von(&person)
}

pub(crate) fn gleiche_adresse(eine: &str, andere: &str) -> bool {
    eine.trim().to_lowercase() == andere.trim().to_lowercase()
}

/// „Muster, Max (Vertrieb)“ heisst Max Muster: ohne Zusatz, Vorname vorn.
pub(crate) fn vorname_zuerst(name: &str) -> String {
    let ohne_zusatz = match name.split_once(['(', '[']) {
        Some((vorn, _)) if vorn.contains(char::is_alphanumeric) => vorn,
        _ => name,
    };
    match ohne_zusatz.split_once(',') {
        Some((nachname, vorname)) => format!("{} {}", vorname.trim(), nachname.trim()),
        None => ohne_zusatz.to_owned(),
    }
    .trim()
    .to_owned()
}

/// Erster und letzter Wortanfang. `None`, wenn der Name nichts hergibt oder
/// in Wahrheit eine Adresse ist.
fn initialen_aus_name(name: &str) -> Option<String> {
    let name = name.trim_matches(|z: char| z.is_whitespace() || z.is_ascii_punctuation());
    if name.contains('@') && !name.contains(char::is_whitespace) {
        return None;
    }
    let anfaenge: Vec<String> = vorname_zuerst(name)
        .split_whitespace()
        .filter_map(wortanfang)
        .collect();
    // Zahlen nur, wenn es keine Buchstaben gibt: „Agentur 24“ ist „A“.
    let buchstaben: Vec<&String> = anfaenge
        .iter()
        .filter(|anfang| anfang.starts_with(char::is_alphabetic))
        .collect();
    match buchstaben.as_slice() {
        [] => anfaenge.first().cloned(),
        [einer] => Some((*einer).clone()),
        [erster, .., letzter] => Some(format!("{erster}{letzter}")),
    }
}

fn initiale_aus_adresse(adresse: &str) -> Option<String> {
    let adresse = adresse.trim();
    let vor_at = adresse.rsplit_once('@').map_or(adresse, |(vorn, _)| vorn);
    wortanfang(vor_at)
}

/// Der erste Buchstabe oder die erste Ziffer eines Wortes, gross. Emoji,
/// Anführungszeichen und andere Zeichen davor zählen nicht.
fn wortanfang(wort: &str) -> Option<String> {
    let mut zeichen = wort.chars().skip_while(|z| !z.is_alphanumeric());
    let erster = zeichen.next()?;
    let mut gross = erster.to_uppercase();
    let mut anfang = match (gross.next(), gross.next()) {
        (Some(eins), None) => eins.to_string(),
        // „ß“ und Ligaturen würden zu mehreren Zeichen.
        _ => erster.to_string(),
    };
    // Zerlegte Umlaute (macOS schreibt „U“ + Trema): Das Zeichen gehört dazu.
    anfang.extend(zeichen.take_while(|z| ('\u{300}'..='\u{36F}').contains(z)));
    Some(anfang)
}

/// FNV-1a über die kleingeschriebene Adresse. Von Hand, weil `DefaultHasher`
/// zwischen Rust-Fassungen anders rechnen darf: Nach einem Update sähe jeder
/// Absender anders aus.
fn farbe(adresse: &str) -> u32 {
    let streuwert = adresse
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |wert, byte| {
            (wert ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    Absenderbild::PALETTE[(streuwert % Absenderbild::PALETTE.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: Option<&str>, adresse: &str) -> Adresse {
        Adresse {
            name: name.map(str::to_owned),
            adresse: adresse.to_owned(),
        }
    }

    fn initialen(name: Option<&str>, adresse: &str) -> Option<String> {
        Absenderbild::von(&person(name, adresse)).map(|bild| bild.initialen)
    }

    #[test]
    fn initialen_aus_dem_namen() {
        for (name, soll) in [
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
                initialen(Some(name), "x@beispiel.de").as_deref(),
                Some(soll),
                "{name}"
            );
        }
    }

    #[test]
    fn ohne_brauchbaren_namen_zaehlt_die_adresse() {
        for name in [
            None,
            Some(""),
            Some("  "),
            Some("🎉"),
            Some("\"\""),
            Some("wer@anders.de"),
        ] {
            assert_eq!(
                initialen(name, "info@beispiel.de").as_deref(),
                Some("I"),
                "{name:?}"
            );
        }
        assert_eq!(initialen(None, "_4711@x.de").as_deref(), Some("4"));
        assert_eq!(initialen(None, "@x.de"), None);
        assert_eq!(initialen(Some("🎉"), ""), None);
    }

    /// Feste Werte: Ändert sich einer, sieht nach dem Update jeder Absender
    /// anders aus als auf dem Gerät daneben.
    #[test]
    fn farbe_haengt_nur_an_der_adresse_und_bleibt() {
        assert_eq!(farbe("lena@beispiel.de"), farbe(" Lena@Beispiel.DE "));
        let mit = |name| Absenderbild::von(&person(Some(name), "lena@beispiel.de")).unwrap();
        assert_eq!(mit("Lena Sommer").farbe, mit("Sommer, L.").farbe);
        let gemessen = ["info@beispiel.de", "lena@beispiel.de", "max@beispiel.de"].map(farbe);
        assert_eq!(gemessen, [0x8261CD, 0x007CB7, 0x0C864D]);
    }

    #[test]
    fn farben_sind_gleichmaessig_verteilt() {
        // Übliche Postfachnamen bei vielen Firmen, nicht zufällige Zeichen.
        let namen = ["info", "kontakt", "buchhaltung", "max.muster", "noreply"];
        let mut anzahl = std::collections::HashMap::new();
        for firma in 0..1_000 {
            for name in namen {
                *anzahl
                    .entry(farbe(&format!("{name}@firma{firma}.de")))
                    .or_insert(0_u32) += 1;
            }
        }
        let erwartet = 5_000.0 / Absenderbild::PALETTE.len() as f64;
        for farbe in Absenderbild::PALETTE {
            let anteil = f64::from(anzahl.get(&farbe).copied().unwrap_or(0)) / erwartet;
            println!("{farbe:06X}: {anteil:.2}");
            assert!((0.8..1.2).contains(&anteil), "{farbe:06X}: {anteil:.2}");
        }
    }

    fn kontrast(eine: u32, andere: u32) -> f64 {
        let helligkeit = |farbe: u32| {
            let linear = |stelle: u32| {
                let wert = f64::from((farbe >> stelle) & 0xFF) / 255.0;
                if wert <= 0.04045 {
                    wert / 12.92
                } else {
                    ((wert + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        };
        let (a, b) = (helligkeit(eine), helligkeit(andere));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// WCAG AA für die Schrift. Sie steht im Kreis, nie auf dem Grund
    /// dahinter — die Zahl gilt deshalb in jedem Farbschema.
    #[test]
    fn jede_farbe_haelt_den_kontrast_zur_schrift() {
        for farbe in Absenderbild::PALETTE {
            let wert = kontrast(SCHRIFT, farbe);
            println!("{farbe:06X}: {wert:.2}");
            assert!(wert >= 4.5, "{farbe:06X}: {wert:.2}");
        }
        // Gegenprobe: Die Rechnung kann auch Nein sagen (Weiss auf Honig).
        assert!(kontrast(SCHRIFT, 0xFABE00) < 4.5);
    }

    #[test]
    fn der_erste_fremde_empfaenger_gilt() {
        let ich = person(Some("Ich Selbst"), "ich@beispiel.de");
        let eva = person(Some("Eva Klein"), "eva@beispiel.de");
        let bild = |an: &[Adresse]| {
            Absenderbild::fuer_empfaenger(an, "ICH@beispiel.de").map(|bild| bild.initialen)
        };
        assert_eq!(bild(&[ich.clone(), eva]).as_deref(), Some("EK"));
        assert_eq!(bild(&[ich]).as_deref(), Some("IS"), "Notiz an sich selbst");
        assert_eq!(bild(&[]), None);
    }

    mod im_postfach {
        use super::super::*;
        use crate::fehler::Ergebnis;
        use crate::kern::Kern;
        use crate::{Einrichtung, Ereignis, EreignisHoerer, Tresor};
        use std::sync::Arc;

        struct Attrappe;

        impl Tresor for Attrappe {
            fn lies(&self, _kennung: String) -> Ergebnis<Option<String>> {
                Ok(None)
            }
            fn schreib(&self, _kennung: String, _geheimnis: String) -> Ergebnis<()> {
                Ok(())
            }
            fn loesche(&self, _kennung: String) -> Ergebnis<()> {
                Ok(())
            }
        }

        impl EreignisHoerer for Attrappe {
            fn hoere(&self, _ereignis: Ereignis) {}
        }

        fn postfach() -> (Arc<Kern>, tempfile::TempDir) {
            let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
            let kern = Kern::neu(
                Einrichtung {
                    datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
                },
                Arc::new(Attrappe),
                Arc::new(Attrappe),
            )
            .expect("Kern");
            {
                let speicher = kern.speicher().expect("Speicher");
                speicher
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
                for pfad in ["INBOX", "Sent"] {
                    speicher
                        .save_folder(&format!("k1/{pfad}"), "k1", pfad, '/')
                        .expect("Ordner");
                }
            }
            kern.postbuch.gesendet_merken("k1", "k1/Sent");
            (kern, verzeichnis)
        }

        /// `am` ist zugleich die Kennung.
        fn mail(
            kern: &Kern,
            pfad: &str,
            thread: &str,
            am: i64,
            von: (&str, &str),
            an: Option<&str>,
        ) {
            let id = format!("k1/{pfad}/{am}");
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .write_messages(&[mail_store::MessageRow {
                    id: id.clone(),
                    account_id: "k1".into(),
                    folder_id: format!("k1/{pfad}"),
                    server_id: am.to_string(),
                    message_id: Some(format!("{am}@beispiel.de")),
                    thread_key: thread.into(),
                    subject: "Angebot".into(),
                    subject_normalized: "angebot".into(),
                    from_name: Some(von.0.into()),
                    from_address: von.1.into(),
                    sent_at: am,
                    size: 1,
                    flags: String::new(),
                    seen: true,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                }])
                .expect("Nachricht");
            if let Some(an) = an {
                let roh = format!(
                    "From: {}\r\nTo: {an}\r\nSubject: Angebot\r\n\r\nHallo\r\n",
                    von.1
                );
                speicher
                    .write_body(&id, None, None, roh.as_bytes())
                    .expect("Körper");
            }
        }

        async fn zeile(kern: &Kern, pfad: &str) -> crate::ThreadZeile {
            let seite = kern
                .threads(format!("k1/{pfad}"), None, 10)
                .await
                .expect("Liste");
            assert_eq!(seite.zeilen.len(), 1);
            seite.zeilen[0].clone()
        }

        async fn bild(kern: &Kern, pfad: &str) -> Option<Absenderbild> {
            zeile(kern, pfad).await.absenderbild
        }

        async fn wer(kern: &Kern, pfad: &str) -> String {
            zeile(kern, pfad).await.beteiligte.join(", ")
        }

        const ICH: (&str, &str) = ("Ich Selbst", "Ich@beispiel.de");
        const LENA: (&str, &str) = ("Lena Sommer", "lena@beispiel.de");
        const MAX: (&str, &str) = ("Muster, Max", "max@beispiel.de");

        #[tokio::test]
        async fn der_letzte_fremde_absender_steht_vor_dem_gespraech() {
            let (kern, _ordner) = postfach();
            mail(&kern, "INBOX", "t", 1, LENA, None);
            mail(&kern, "INBOX", "t", 2, MAX, None);
            mail(&kern, "INBOX", "t", 3, ICH, Some("lena@beispiel.de"));
            let bild = bild(&kern, "INBOX").await.expect("Bild");
            assert_eq!(bild.initialen, "MM");
            assert_eq!(bild.farbe, farbe("max@beispiel.de"));

            let funde = kern
                .suchen("k1".into(), "Angebot".into(), 10)
                .await
                .expect("Suche");
            assert_eq!(funde.treffer[0].zeile.absenderbild, Some(bild));
        }

        #[tokio::test]
        async fn in_gesendet_steht_der_empfaenger() {
            let (kern, _ordner) = postfach();
            // Unter einer Zweitadresse verschickt: auch das ist man selbst.
            let zweit = ("Ich Selbst", "vertrieb@beispiel.de");
            mail(
                &kern,
                "Sent",
                "t",
                1,
                zweit,
                Some("\"Sommer, Lena\" <lena@beispiel.de>"),
            );
            let bild = bild(&kern, "Sent").await.expect("Bild");
            assert_eq!(bild.initialen, "LS");
            assert_eq!(bild.farbe, farbe("lena@beispiel.de"));
        }

        /// Bis #11648 hat der Abgleich den Namen nicht abgelegt. Diese Mails
        /// kommen nicht noch einmal; ihr Name steht nur in der Rohfassung.
        #[tokio::test]
        async fn bestand_ohne_namen_nimmt_ihn_aus_der_rohfassung() {
            let (kern, _ordner) = postfach();
            mail(&kern, "INBOX", "t", 1, LENA, None);
            let speicher = |befehl: &dyn Fn(&mut mail_store::Store)| {
                befehl(&mut kern.speicher().expect("Speicher"))
            };
            speicher(&|speicher| {
                speicher
                    .connection()
                    .execute("UPDATE nachrichten SET von_name = NULL", [])
                    .expect("alter Bestand");
            });
            assert_eq!(bild(&kern, "INBOX").await.expect("Bild").initialen, "L");
            speicher(&|speicher| {
                speicher
                    .write_body(
                        "k1/INBOX/1",
                        None,
                        None,
                        b"From: \"Sommer, Lena\" <Lena@beispiel.de>\r\n\r\nHallo\r\n",
                    )
                    .expect("Körper");
            });
            assert_eq!(bild(&kern, "INBOX").await.expect("Bild").initialen, "LS");
        }

        /// Der Letzte steht vorn: zu ihm gehört der Kreis. Man selbst kommt
        /// nie vor, auch nicht in anderer Schreibweise der Adresse.
        #[tokio::test]
        async fn in_der_zeile_stehen_die_namen_der_fremden() {
            let (kern, _ordner) = postfach();
            mail(&kern, "INBOX", "t", 1, LENA, None);
            assert_eq!(wer(&kern, "INBOX").await, "Lena Sommer");
            mail(&kern, "INBOX", "t", 2, ICH, Some("lena@beispiel.de"));
            assert_eq!(wer(&kern, "INBOX").await, "Lena Sommer");
            mail(&kern, "INBOX", "t", 3, MAX, None);
            assert_eq!(wer(&kern, "INBOX").await, "Max Muster, Lena S.");
            // Noch eine von Lena: Sie rückt vor und steht nicht doppelt da.
            mail(
                &kern,
                "INBOX",
                "t",
                4,
                ("Lena Sommer", "Lena@beispiel.de"),
                None,
            );
            assert_eq!(wer(&kern, "INBOX").await, "Lena Sommer, Max M.");
            assert_eq!(bild(&kern, "INBOX").await.expect("Bild").initialen, "LS");

            let funde = kern
                .suchen("k1".into(), "Angebot".into(), 10)
                .await
                .expect("Suche");
            assert_eq!(funde.treffer[0].zeile.beteiligte, ["Lena Sommer", "Max M."]);
        }

        #[tokio::test]
        async fn gesendetes_nennt_den_empfaenger() {
            for (an, soll) in [
                ("Eva Klein <eva@beispiel.de>", "An: Eva Klein"),
                ("eva@beispiel.de", "An: eva@beispiel.de"),
                (
                    "ich@beispiel.de, Eva Klein <eva@beispiel.de>, Max Muster <max@beispiel.de>",
                    "An: Eva Klein, Max M.",
                ),
                ("Ich Selbst <ich@beispiel.de>", "An: mich"),
                ("", "(ohne Empfänger)"),
            ] {
                let (kern, _ordner) = postfach();
                mail(&kern, "Sent", "t", 1, ICH, Some(an));
                assert_eq!(wer(&kern, "Sent").await, soll, "{an}");
            }
        }

        /// Alter Bestand, dessen Rohfassung nie geholt wurde: Genannt wird,
        /// wer im Gespräch geschrieben hat, nie man selbst.
        #[tokio::test]
        async fn ohne_bekannten_empfaenger_steht_der_aus_dem_gespraech_da() {
            let (kern, _ordner) = postfach();
            mail(&kern, "Sent", "t", 2, ICH, None);
            assert_eq!(wer(&kern, "Sent").await, "An: …");
            mail(&kern, "INBOX", "t", 1, LENA, None);
            assert_eq!(wer(&kern, "Sent").await, "An: Lena Sommer");
        }

        /// Nachgetragen wird stapelweise, und danach kommt die Liste ohne
        /// Rohfassung aus: Hier ist sie weg, Namen und Bild stehen noch da.
        #[tokio::test]
        async fn bestand_bekommt_empfaenger_und_namen_aus_der_rohfassung() {
            let (kern, _ordner) = postfach();
            mail(
                &kern,
                "Sent",
                "s",
                1,
                ICH,
                Some("Eva Klein <eva@beispiel.de>"),
            );
            mail(
                &kern,
                "Sent",
                "s",
                2,
                ICH,
                Some("\"Muster, Max\" <max@beispiel.de>"),
            );
            mail(&kern, "INBOX", "t", 3, LENA, Some("ich@beispiel.de"));
            let befehl = |sql: &str| {
                let speicher = kern.speicher().expect("Speicher");
                speicher.connection().execute(sql, []).expect(sql);
            };
            befehl(
                "UPDATE koerper SET roh = CAST('From: \"Sommer, Lena\" <lena@beispiel.de>' AS BLOB)
                 WHERE nachricht_id = 'k1/INBOX/3'",
            );
            befehl("UPDATE nachrichten SET von_name = NULL");
            assert_eq!(wer(&kern, "Sent").await, "An: Muster, Max", "auch vorher");

            assert_eq!(kern.empfaenger_nachtragen(2).expect("nachtragen"), 2);
            assert_eq!(kern.empfaenger_nachtragen(2).expect("nachtragen"), 1);
            assert_eq!(kern.empfaenger_nachtragen(2).expect("nachtragen"), 0);
            befehl("UPDATE koerper SET roh = NULL");
            assert_eq!(wer(&kern, "Sent").await, "An: Muster, Max");
            assert_eq!(bild(&kern, "Sent").await.expect("Bild").initialen, "MM");
            assert_eq!(wer(&kern, "INBOX").await, "Sommer, Lena");
        }

        /// Was die Bilder kosten, in „Gesendet“ und in einem Eingang aus der
        /// Zeit ohne abgelegte Namen: je 1.200 Gespräche, jede zehnte Mail mit
        /// 3 MB Anhang. `cargo test -p mail-core --lib
        /// ladezeit -- --ignored --nocapture`
        #[tokio::test]
        #[ignore = "Messung, kein Urteil"]
        async fn ladezeit_der_liste() {
            let (kern, _ordner) = postfach();
            let anhang = "QUJD".repeat(750_000);
            for (ordner, pfad) in ["Sent", "INBOX"].into_iter().enumerate() {
                for am in 1..=1_200 {
                    let kunde = (
                        format!("Kunde Nummer{am}"),
                        format!("kunde{am}@beispiel.de"),
                    );
                    let kunde = (kunde.0.as_str(), kunde.1.as_str());
                    let (von, an) = if ordner == 0 {
                        (ICH, kunde)
                    } else {
                        (kunde, ICH)
                    };
                    let an = format!("{} <{}>", an.0, an.1);
                    mail(&kern, pfad, &format!("{pfad}{am}"), am, von, Some(&an));
                    let dazu = if am % 10 == 0 {
                        anhang.as_str()
                    } else {
                        "Hallo"
                    };
                    let roh = format!("From: {} <{}>\r\nTo: {an}\r\n\r\n{dazu}", von.0, von.1);
                    kern.speicher()
                        .expect("Speicher")
                        .write_body(&format!("k1/{pfad}/{am}"), None, None, roh.as_bytes())
                        .expect("Körper");
                }
            }
            kern.speicher()
                .expect("Speicher")
                .connection()
                .execute("UPDATE nachrichten SET von_name = NULL", [])
                .expect("alter Bestand");
            for (stand, pfad, anzahl) in ["vor", "nach"].into_iter().flat_map(|stand| {
                ["Sent", "INBOX"]
                    .into_iter()
                    .flat_map(move |pfad| [50, 100, 1_200].map(|anzahl| (stand, pfad, anzahl)))
            }) {
                if stand == "nach" {
                    let beginn = std::time::Instant::now();
                    let mut gesamt = 0;
                    while let Ok(anzahl @ 1..) = kern.empfaenger_nachtragen(200) {
                        gesamt += anzahl;
                    }
                    if gesamt > 0 {
                        println!("{gesamt} nachgetragen in {:?}", beginn.elapsed());
                    }
                }
                let ordner_id = format!("k1/{pfad}");
                let (mut ohne, mut mit) = (Vec::new(), Vec::new());
                for _ in 0..15 {
                    let beginn = std::time::Instant::now();
                    let zeilen = kern
                        .speicher()
                        .expect("Speicher")
                        .threads(&ordner_id, None, anzahl);
                    ohne.push(beginn.elapsed());
                    assert_eq!(zeilen.expect("Liste").len(), anzahl as usize);

                    let beginn = std::time::Instant::now();
                    let seite = kern.threads(ordner_id.clone(), None, anzahl).await;
                    mit.push(beginn.elapsed());
                    let zeilen = seite.expect("Liste").zeilen;
                    assert!(zeilen.iter().all(|zeile| {
                        zeile
                            .absenderbild
                            .as_ref()
                            .is_some_and(|bild| bild.initialen == "KN")
                    }));
                }
                ohne.sort();
                mit.sort();
                println!(
                    "{stand} dem Nachtragen, {pfad}, {anzahl} Zeilen: ohne Bilder {:?}, mit {:?}",
                    ohne[7], mit[7]
                );
            }
        }

        /// Vor dem Vorladen sind die Empfänger unbekannt. Dann nie die
        /// eigenen Initialen, sondern der andere im Gespräch oder nichts.
        #[tokio::test]
        async fn ohne_rohfassung_stehen_in_gesendet_nie_die_eigenen_initialen() {
            let (kern, _ordner) = postfach();
            mail(&kern, "Sent", "t", 2, ICH, None);
            assert_eq!(bild(&kern, "Sent").await, None);
            mail(&kern, "INBOX", "t", 1, LENA, None);
            assert_eq!(bild(&kern, "Sent").await.expect("Bild").initialen, "LS");
        }
    }

    /// The exported form gives the same circle as the list.
    #[test]
    fn sender_avatar_matches_the_list() {
        let jana = person(Some("Jana Albrecht"), "jana@beispiel.de");
        assert_eq!(sender_avatar(jana.clone()), Absenderbild::von(&jana));
        assert_eq!(sender_avatar(jana).map(|bild| bild.initialen).as_deref(), Some("JA"));
    }
}
