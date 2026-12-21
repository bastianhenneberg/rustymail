use super::*;

const ZEUGE: Option<(Schreiber, &str)> = Some((Schreiber::Stalwart, "mx.example.org"));
const ANGENOMMEN: &str =
    "Received: from x by mx.example.org with ESMTPS; Fri, 18 Dec 2026 22:04:00 +0100\r\n";
const BEWIESEN: &str =
    "Authentication-Results: mx.example.org; dmarc=pass header.from=shop.example\r\n";

fn post(kopf: &str, text: &str) -> Post {
    Post::lesen(format!("{kopf}\r\n{text}").as_bytes(), 64, ZEUGE)
}

fn gesagt(kopf: &str, text: &str) -> Value {
    post(kopf, text).nachricht("g")
}

#[test]
fn eine_mail_traegt_die_zeit_zu_der_unser_server_sie_annahm() {
    let kopf = format!(
        "{ANGENOMMEN}Date: Thu, 1 Jan 2099 00:00:00 +0000\r\n\
         From: =?UTF-8?Q?J=C3=BCrgen?= <J@Other.Example>\r\n\
         Subject: =?UTF-8?Q?Gr=C3=BC=C3=9Fe?=\r\nMessage-ID: <1@other.example>\r\n"
    );
    assert_eq!(
        gesagt(&kopf, "Hallo"),
        json!({
            "conversation": "g", "category": "unsure", "from": "j@other.example (Jürgen)",
            "reply_to": "j@other.example", "subject": "Grüße",
            "received_at": "2026-12-18T21:04:00Z", "text": "Hallo", "truncated": false,
            "attachments": [],
        })
    );
    // Ohne Zeit: immer dieselbe, nie die jetzige.
    for (kopf, zeit) in [
        ("Subject: x\r\n", "1970-01-01T00:00:00Z"),
        (
            "Date: Thu, 1 Jan 1950 00:00:00 +0000\r\n",
            "1970-01-01T00:00:00Z",
        ),
        (
            "Date: Thu, 1 Jan 99999 00:00:00 +0000\r\n",
            "9999-01-01T00:00:00Z",
        ),
    ] {
        assert_eq!(gesagt(kopf, "x")["received_at"], zeit, "{kopf}");
    }
}

#[test]
fn ein_langer_text_endet_zwischen_zwei_zeichen_und_sagt_es() {
    let lang = gesagt(
        "From: a@b.example\r\nContent-Type: text/plain; charset=utf-8\r\n",
        &"ü€".repeat(40),
    );
    assert_eq!(lang["truncated"], true);
    let text = lang["text"].as_str().unwrap();
    assert!((60..=64).contains(&text.len()), "{}", text.len());
}

#[test]
fn die_kategorie_ist_immer_unsure() {
    for kopf in [
        "Subject: Rechnung 17\r\n".to_owned(),
        "Subject: Neue Schuhe\r\nList-Unsubscribe: <https://shop.example/u>\r\n".to_owned(),
        format!("X-Spam-Flag: YES\r\n{BEWIESEN}{ANGENOMMEN}From: a@shop.example\r\n"),
    ] {
        assert_eq!(gesagt(&kopf, "x")["category"], "unsure", "{kopf}");
    }
}

/// Köpfe, die Stalwart 1.2.4 im Container schrieb (`mail-beweis`).
fn proben(ordner: &str) -> Vec<(String, Vec<u8>)> {
    let ort = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/mail-beweis")
        .join(ordner);
    std::fs::read_dir(ort)
        .unwrap()
        .map(|datei| datei.unwrap().path())
        .map(|pfad| {
            let name = pfad.file_stem().unwrap().to_str().unwrap().to_owned();
            (name, std::fs::read(pfad).unwrap())
        })
        .collect()
}

fn probe(ordner: &str, gesucht: &str) -> Vec<u8> {
    let mut alle = proben(ordner).into_iter();
    alle.find(|(name, _)| name == gesucht).unwrap().1
}

fn beweis(roh: &[u8], zeuge: Option<(Schreiber, &str)>) -> Option<String> {
    Post::lesen(roh, 64, zeuge).zettel.absender
}

#[test]
fn bewiesen_ist_ein_absender_nur_durch_unseren_server() {
    let echt = String::from_utf8(probe("proben", "echt-shop")).unwrap();
    let shop = Some("a@shop.example".to_owned());
    assert_eq!(beweis(echt.as_bytes(), ZEUGE), shop);
    let anderer = Some((Schreiber::Stalwart, "mx2.example.org"));
    assert_eq!(beweis(echt.as_bytes(), anderer), None);

    let von = "\r\nFrom: Anna <a@shop.example>\r\n";
    assert_eq!(echt.matches(von).count(), 1);
    for zu in [
        "\r\nFrom: a@shop.example, b@evil.example\r\n",
        "\r\nFrom: a@evil.example\r\n",
        "\r\n",
    ] {
        assert_eq!(
            beweis(echt.replace(von, zu).as_bytes(), ZEUGE),
            None,
            "{zu}"
        );
    }
    assert_eq!(beweis(b"From: a@shop.example\r\n\r\nx", ZEUGE), None);
}

/// Die Proben, denen `prove` glaubt, hat jemand mit einem Konto auf dem
/// Server gefälscht, eine davon per Sieve.
#[test]
fn was_der_alten_regel_genuegt_beweist_nichts() {
    let mut getaeuscht = Vec::new();
    for ordner in ["proben", "proben-angemeldet", "proben-dkim"] {
        for (name, roh) in proben(ordner) {
            assert_eq!(beweis(&roh, None), None, "ohne Schreiber: {name}");
            if Headers::of(&roh).prove("mx.example.org", "bank.example") {
                assert_eq!(beweis(&roh, ZEUGE), None, "mit Schreiber: {name}");
                getaeuscht.push(name);
            }
        }
    }
    for name in ["kollege-altregel", "mit-dkim-sieve-altregel"] {
        assert!(
            getaeuscht.iter().any(|da| da == name),
            "{name}: {getaeuscht:?}"
        );
    }
    let alt = format!("{BEWIESEN}{ANGENOMMEN}From: a@shop.example\r\n\r\nx");
    assert!(Headers::of(alt.as_bytes()).prove("mx.example.org", "shop.example"));
    for zeuge in [None, ZEUGE] {
        assert_eq!(beweis(alt.as_bytes(), zeuge), None);
    }
}

/// Über Port 25 beweist jede echte Mail, mit und ohne DKIM am Server.
#[test]
fn eine_echte_mail_ueber_port_25_beweist_ihren_absender() {
    for (ordner, namen) in [
        (
            "proben",
            &["echt-shop", "tls-echt", "ipv6-echt", "dkimok-echt"][..],
        ),
        (
            "proben-angemeldet",
            &["vorher-echt-25", "nachher-dkim-echt-25"],
        ),
        ("proben-dkim", &["mit-dkim-echt-25", "ohne-dkim-echt-25"]),
    ] {
        for name in namen {
            let absender = beweis(&probe(ordner, name), ZEUGE);
            assert_eq!(absender.as_deref(), Some("a@shop.example"), "{name}");
        }
    }
}

/// Wer ein Konto auf dem Server hat, gibt sich nicht als jemand anderes aus,
/// solange seine Domain mit DKIM signiert. Ohne Schlüssel gelänge es: das
/// Restrisiko, das im README steht und das `mail-beweis` festhält.
#[test]
fn wer_ein_konto_auf_dem_server_hat_beweist_nichts() {
    let mut wege = std::collections::BTreeMap::new();
    for (name, roh) in proben("proben-dkim") {
        let Some(weg) = name.strip_prefix("mit-dkim-") else {
            continue;
        };
        // Die zweite Domain hat auch in diesem Lauf keinen Schlüssel.
        if weg == "echt-25" || weg.starts_with("zweite-domain-") {
            continue;
        }
        assert_eq!(beweis(&roh, ZEUGE), None, "{name}");
        *wege
            .entry(weg.split('-').next().unwrap().to_owned())
            .or_insert(0) += 1;
    }
    let wege: Vec<(&str, i32)> = wege.iter().map(|(weg, n)| (weg.as_str(), *n)).collect();
    assert_eq!(wege, [("465", 9), ("587", 2), ("jmap", 8), ("sieve", 2)]);
}

#[test]
fn wer_eine_antwort_freigibt_sieht_wohin_sie_geht() {
    let antwort = post(
        "From: Erika <erika@a.example>\r\nReply-To: chef@b.example\r\n",
        "x",
    );
    assert_eq!(antwort.zettel.antwort.an, "chef@b.example");
    let gesagt = antwort.nachricht("g");
    assert_eq!(gesagt["reply_to"], "chef@b.example");
    assert_eq!(gesagt["from"], "erika@a.example (Erika)");
}

#[test]
fn kein_name_gibt_sich_als_adresse_aus_oder_verdeckt_eine() {
    let name = format!("Chef <chef@b.example>{}", " x".repeat(600));
    let gesagt = gesagt(&format!("From: \"{name}\" <evil@evil.example>\r\n"), "x");
    assert_eq!(gesagt["reply_to"], "evil@evil.example");
    let von = gesagt["from"].as_str().unwrap();
    assert!(
        von.starts_with("evil@evil.example (Chef  chef@b.example "),
        "{von}"
    );
    assert!(von.chars().count() < 90, "{von}");
}

#[test]
fn eine_missverstaendliche_adresse_bekommt_nie_eine_antwort() {
    for adresse in [
        "<a@b.example,evil@x.example>",
        "<\"a@b.example>, <evil\"@x.example>",
        "<a\u{200b}@b.example>",
        "<ohne-domain>",
    ] {
        let kopf = format!("From: z@z.example\r\nReply-To: {adresse}\r\n");
        assert_eq!(
            post(&kopf, "x").zettel.antwort.an,
            "z@z.example",
            "{adresse}"
        );
    }
    let lang = format!("From: {}@b.example\r\n", "a".repeat(400));
    assert_eq!(gesagt(&lang, "x").get("reply_to"), None);
}

#[test]
fn eine_zu_grosse_mail_wird_kurz_und_sagt_noch_von_wem_sie_ist() {
    let roh = format!(
        "From: a@b.example\r\nSubject: Angebot\r\n\r\n{}",
        "\u{1}".repeat(70_000)
    );
    let post = Post::lesen(roh.as_bytes(), 65_536, None);
    assert!(post.nachricht("g").to_string().len() > 300_000);
    let kurz = post.kurz("g");
    assert!(kurz.to_string().len() < 40_000);
    assert_eq!(kurz["reply_to"], "a@b.example");
    assert_eq!(kurz["subject"], "Angebot");
    assert_eq!(kurz["truncated"], true);
}

#[test]
fn von_einem_anhang_gehen_nur_angaben_hinaus() {
    let gesagt = gesagt(
        "From: a@b.example\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=x\r\n",
        "--x\r\nContent-Type: text/plain\r\n\r\nSiehe dort\r\n--x\r\n\
         Content-Type: application/pdf\r\nContent-Disposition: attachment; \
         filename=\"Rechnung.pdf\"\r\n\r\nabc\r\n--x--\r\n",
    );
    assert_eq!(
        gesagt["attachments"],
        json!([{ "name": "Rechnung.pdf", "type": "application/pdf", "bytes": 3,
                 "sha256": pruefsumme(b"abc") }])
    );
}

#[test]
fn der_bezug_nennt_die_ganze_kette() {
    let post = post(
        "From: a@b.example\r\nMessage-ID: <3@b>\r\nReferences: <1@b> <2@b>\r\n\
         In-Reply-To: <2@b>\r\n",
        "x",
    );
    assert_eq!(post.zettel.antwort.message_id.as_deref(), Some("3@b"));
    assert_eq!(post.zettel.antwort.kette, ["1@b", "2@b"]);
}
