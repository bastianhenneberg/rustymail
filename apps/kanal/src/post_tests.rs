use super::*;

const ANGENOMMEN: &str =
    "Received: from x by mx.example.org with ESMTPS; Fri, 18 Dec 2026 22:04:00 +0100\r\n";
const BEWIESEN: &str =
    "Authentication-Results: mx.example.org; dmarc=pass header.from=shop.example\r\n";

fn post(kopf: &str, text: &str) -> Post {
    Post::lesen(
        format!("{kopf}\r\n{text}").as_bytes(),
        64,
        Some("mx.example.org"),
    )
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

#[test]
fn bewiesen_ist_ein_absender_nur_durch_unseren_server() {
    let absender = |kopf: &str| post(kopf, "x").zettel.absender;
    let von = "From: a@shop.example\r\n";
    let bewiesene = Some("a@shop.example".to_owned());
    assert_eq!(absender(&format!("{BEWIESEN}{ANGENOMMEN}{von}")), bewiesene);
    assert_eq!(absender(&format!("{ANGENOMMEN}{BEWIESEN}{von}")), None);
    assert_eq!(absender(von), None);
    let zwei = "From: a@shop.example, b@evil.example\r\n";
    assert_eq!(absender(&format!("{BEWIESEN}{ANGENOMMEN}{zwei}")), None);
    let roh = format!("{BEWIESEN}{ANGENOMMEN}{von}\r\nx");
    assert_eq!(Post::lesen(roh.as_bytes(), 64, None).zettel.absender, None);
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
