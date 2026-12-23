use super::*;
use std::{collections::BTreeMap, fs, path::Path};

const WIR: &str = "mx.example.org";
const BANK: &str = "bank.example";
const LADEN: &str = "shop.example";

/// Die Köpfe, die Stalwart 1.2.4 im eigenen Container schrieb, je Einlieferung.
fn proben() -> BTreeMap<String, Vec<u8>> {
    proben_aus("proben")
}

fn proben_aus(ordner: &str) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(ordner))
        .unwrap()
        .map(|datei| datei.unwrap().path())
        .map(|pfad| {
            let name = pfad.file_stem().unwrap().to_str().unwrap().to_owned();
            (name, fs::read(pfad).unwrap())
        })
        .collect()
}

fn probe(name: &str) -> String {
    String::from_utf8(proben().remove(name).unwrap()).unwrap()
}

fn beweist(kopf: &str, domain: &str) -> bool {
    Headers::of(kopf.as_bytes()).prove_by(Schreiber::Stalwart, WIR, domain)
}

/// Ein echter Kopf, dessen Ergebniszeile durch `zeile` ersetzt ist.
fn mit_ergebnissen(zeile: &str) -> String {
    let echt = probe("echt-shop");
    let (oben, rest) = echt.split_once("Authentication-Results:").unwrap();
    let (_, unten) = rest.split_once("Received-SPF:").unwrap();
    format!("{oben}Authentication-Results: {zeile}\r\nReceived-SPF:{unten}")
}

const HELO: &str = "spf=pass (mx.example.org: domain of postmaster@a.example designates \
     192.0.2.1 as permitted sender) smtp.helo=a.example";
const UMSCHLAG: &str = "spf=pass (mx.example.org: domain of a@a.example designates 192.0.2.1 \
     as permitted sender) smtp.mailfrom=a@a.example";
const IPREV: &str = "iprev=pass policy.iprev=192.0.2.1";
const PASS: &str = "dmarc=pass header.from=shop.example policy.dmarc=quarantine";

#[test]
fn echte_mails_beweisen_ihren_absender() {
    for name in [
        "echt-shop",
        "echt-leerer-absender",
        "dkimok-echt",
        "dkimok-echt-fremder-umschlag",
        "tls-echt",
        "ipv6-echt",
    ] {
        let kopf = probe(name);
        assert!(beweist(&kopf, LADEN), "{name}");
        assert!(beweist(&kopf, "SHOP.example"), "{name}");
        for fremd in [BANK, "", "example", "shop.example.evil.example"] {
            assert!(!beweist(&kopf, fremd), "{name} {fremd}");
        }
        assert!(
            !Headers::of(kopf.as_bytes()).prove(WIR, LADEN),
            "{name}: ohne genannten Schreiber bleibt es bei der alten Regel"
        );
        let anderer = Headers::of(kopf.as_bytes());
        assert!(!anderer.prove_by(Schreiber::Stalwart, "mx2.example.org", LADEN));
    }
}

/// Die Zeile des echten Servers, Namen ersetzt.
#[test]
fn die_form_des_echten_servers_gilt() {
    assert!(beweist(
        &mit_ergebnissen(
            "mx.example.org; dkim=pass header.d=shop.example header.s=protonmail2 \
             header.b=KnmtAhcA; spf=pass (mx.example.org: domain of \
             postmaster@mail-24430.shop.example designates 192.0.2.30 as permitted sender) \
             smtp.helo=mail-24430.shop.example; spf=pass (mx.example.org: domain of \
             anna@shop.example designates 192.0.2.30 as permitted sender) \
             smtp.mailfrom=anna@shop.example; iprev=pass policy.iprev=192.0.2.30; dmarc=pass \
             header.from=shop.example policy.dmarc=quarantine"
        ),
        LADEN
    ));
}

/// Alle Einlieferungen geben sich im `From` als bank.example aus oder
/// verstecken es irgendwo. Bestehen darf das nur, wer ein Konto auf dem
/// Server hat und nicht signiert wird: Voraussetzung 2.
#[test]
fn kein_angriff_aus_dem_container_beweist_bank_example() {
    let proben = proben();
    assert_eq!(proben.len(), 124, "eine Probe fehlt oder ist neu");
    let bewiesen: Vec<&str> = proben
        .iter()
        .filter(|(_, kopf)| Headers::of(kopf).prove_by(Schreiber::Stalwart, WIR, BANK))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(bewiesen, ["kollege-voll"]);
}

/// Was der Umschlag, HELO oder die Signatur sagt, ändert auch nichts, wenn
/// DMARC für die Domain des Angreifers wirklich bestand.
#[test]
fn ein_echtes_pass_gilt_nur_fuer_seine_eigene_domain() {
    let mut geprueft = 0;
    for (name, kopf) in proben() {
        let Ok(kopf) = String::from_utf8(kopf) else {
            continue;
        };
        let bestanden = kopf.replacen(
            "dmarc=fail (policy not aligned) header.from=bank.example",
            "dmarc=pass header.from=evil.example",
            1,
        );
        if bestanden == kopf {
            continue;
        }
        geprueft += 1;
        assert!(!beweist(&bestanden, BANK), "{name}");
    }
    assert!(geprueft > 80, "{geprueft}");
    let umschlag = probe("mailfrom-04").replacen(
        "dmarc=fail (policy not aligned) header.from=bank.example",
        "dmarc=pass header.from=evil.example",
        1,
    );
    assert!(umschlag.contains(r#"smtp.mailfrom="a\"; dmarc=pass"#));
    assert!(
        beweist(&umschlag, "evil.example"),
        "Anführungszeichen und Escapes werden gelesen, nicht gefürchtet"
    );
}

#[test]
fn wer_ein_konto_hat_verraet_sich_durch_signatur_oder_return_path() {
    for name in [
        "kollege-signiert",
        "kollege-AR-und-Received",
        "kollege-sieve",
        "kollege-sieve-leer",
    ] {
        assert!(!beweist(&probe(name), BANK), "{name}");
    }
    let voll = probe("kollege-voll");
    for (von, zu) in [
        ("ESMTPS id", "ESMTPSA id"),
        ("ESMTPS id", "ESMTPA id"),
        ("ESMTPS id", "LMTP id"),
    ] {
        assert!(!beweist(&voll.replace(von, zu), BANK), "{zu}");
    }
}

/// Jemand mit einem Konto auf dem Server bringt `Received` und Ergebnisse
/// selbst mit: über 465, 587, JMAP und eine Umleitung per Sieve. `vorher` ist
/// die Vorgabe des Servers, `nachher` steht `addReceivedHeader` auf `true`.
#[test]
fn mit_eigenem_received_faelscht_kein_konto_auf_dem_server() {
    let bewiesen = |lauf: &str, domain: &str| -> Vec<String> {
        proben_aus("proben-angemeldet")
            .iter()
            .filter_map(|(name, kopf)| Some((name.strip_prefix(lauf)?, kopf)))
            .filter(|(_, kopf)| Headers::of(kopf).prove_by(Schreiber::Stalwart, WIR, domain))
            .map(|(name, _)| name.to_owned())
            .collect()
    };
    assert_eq!(proben_aus("proben-angemeldet").len(), 36);
    assert_eq!(
        bewiesen("vorher-", BANK),
        [
            "465",
            "465-helo-klammer",
            "465-helo-tab",
            "587-starttls",
            "jmap"
        ],
        "die Lücke ohne DKIM und ohne die Einstellung am Server"
    );
    // Ohne DKIM und mit: Die Signatur wird dafür nicht gebraucht.
    assert!(bewiesen("nachher-", BANK).is_empty());
    assert_eq!(bewiesen("vorher-", LADEN), ["echt-25"]);
    assert_eq!(bewiesen("nachher-", LADEN), ["dkim-echt-25", "echt-25"]);
}

/// Der Server ohne `addReceivedHeader`, wie er eingestellt ist: Allein die
/// `DKIM-Signature` hält ein Konto davon ab, sich als bank.example
/// auszugeben. Jede Fälschung liegt zweimal vor, ohne und mit Schlüssel.
#[test]
fn mit_dkim_faelscht_kein_konto_auf_dem_server() {
    let proben = proben_aus("proben-dkim");
    assert_eq!(proben.len(), 50);
    let gilt = |kopf: &[u8], domain| Headers::of(kopf).prove_by(Schreiber::Stalwart, WIR, domain);
    let (mut faelschungen, mut offen) = (0, 0);
    for (name, mit) in &proben {
        let Some(weg) = name.strip_prefix("mit-dkim-") else {
            continue;
        };
        let ohne = &proben[&format!("ohne-dkim-{weg}")];
        if weg == "echt-25" {
            assert!(gilt(mit, LADEN) && gilt(ohne, LADEN));
            continue;
        }
        // Die zweite Domain hat auch im zweiten Lauf keinen Schlüssel.
        if weg.starts_with("zweite-domain-") {
            assert!(gilt(mit, BANK) && gilt(ohne, BANK), "{weg}");
            continue;
        }
        faelschungen += 1;
        offen += usize::from(gilt(ohne, BANK));
        assert!(!gilt(mit, BANK), "{weg}");
    }
    // Ohne Schlüssel gelten 16. Der Rest: 3 für die alte Regel, 2 per Sieve.
    assert_eq!((faelschungen, offen), (21, 16));
}

/// Das Restrisiko, festgehalten: Ein Schlüssel, der nicht mehr aktiv ist,
/// schützt so wenig wie keiner.
#[test]
fn ein_stillgelegter_schluessel_schuetzt_nicht() {
    let proben = proben_aus("proben-dkim");
    let gilt = |name: &str| Headers::of(&proben[name]).prove_by(Schreiber::Stalwart, WIR, BANK);
    assert!(!gilt("schluessel-aktiv"));
    assert!(gilt("schluessel-stillgelegt"));
}

#[test]
fn eine_angemeldete_einlieferung_ist_nie_bewiesen() {
    let echt = probe("tls-echt");
    assert!(beweist(&echt, LADEN));
    for angemeldet in [
        "ESMTPSA",
        "ESMTPA",
        "UTF8SMTPSA",
        "UTF8SMTPA",
        "esmtpsa",
        "ESMTPSA ESMTPS",
        "ESMTPS ESMTPSA",
        "LMTPSA",
        "LMTPA",
    ] {
        let zeile = format!("with {angemeldet} id ");
        let kopf = echt.replacen("with ESMTPS id ", &zeile, 1);
        assert_ne!(kopf, echt);
        assert!(!beweist(&kopf, LADEN), "{angemeldet}");
        // Auch nicht, wenn darunter alles Echte noch einmal folgt.
        let received = kopf.find("Received: ").unwrap();
        let ergebnisse = kopf.find("Authentication-Results: ").unwrap();
        let darueber = format!("{}{echt}", &kopf[received..ergebnisse]);
        assert!(!beweist(&darueber, LADEN), "{angemeldet}");
    }
}

/// Die alte Regel liest über dem `Received`, und dort schreibt auf einem
/// Stalwart nie der Server, wohl aber ein angemeldeter Absender. Ein
/// Stalwart gehört deshalb nie ohne genannten Schreiber eingestellt.
#[test]
fn ohne_genannten_schreiber_faelscht_ein_konto_auf_dem_server() {
    let kopf = probe("kollege-altregel");
    assert!(kopf.contains("DKIM-Signature:"));
    assert!(Headers::of(kopf.as_bytes()).prove(WIR, BANK));
    assert!(!beweist(&kopf, BANK));
}

#[test]
fn nur_die_felder_des_servers_in_ihrer_reihenfolge_gelten() {
    let echt = probe("echt-shop");
    let feld = |name: &str| {
        let anfang = echt.find(name).unwrap();
        let laenge = echt[anfang..]
            .match_indices("\r\n")
            .find(|(ende, _)| !echt[anfang + ende + 2..].starts_with('\t'))
            .unwrap()
            .0;
        echt[anfang..anfang + laenge + 2].to_owned()
    };
    let (received, ergebnisse, spf) = (
        feld("Received: "),
        feld("Authentication-Results: "),
        feld("Received-SPF: "),
    );
    let gut = format!("{received}{ergebnisse}{spf}");
    assert!(beweist(&gut, LADEN));
    assert!(beweist(
        &format!("X-Original-To: a@example.org\r\n{gut}"),
        LADEN
    ));
    for schlecht in [
        format!("{ergebnisse}{received}{spf}"),
        format!("{ergebnisse}{spf}"),
        format!("{received}{ergebnisse}"),
        format!("{received}{spf}{ergebnisse}"),
        format!("{received}Subject: x\r\n{ergebnisse}{spf}"),
        format!("{received}{received}{ergebnisse}{spf}"),
        format!("Subject: x\r\n{gut}"),
        format!("Return-Path: <a@b.example>\r\n{gut}"),
        format!("DKIM-Signature: v=1\r\n{gut}"),
        format!("{received}{}\t; {PASS}\r\n{spf}", ergebnisse),
        String::new(),
    ] {
        assert!(!beweist(&schlecht, LADEN), "{schlecht}");
    }
    for (von, zu) in [
        ("(Stalwart SMTP)", "(Postfix)"),
        ("by mx.example.org", "by mx2.example.org"),
        ("by mx.example.org", "by mx.example.org.evil.example"),
        (" id 4D", " id x4D"),
        ("from out.shop.example", "from \"out.shop.example"),
        ("from out.shop.example", "from a;b"),
        ("from out.shop.example", "from a by mx.example.org"),
    ] {
        assert!(received.contains(von), "{von}");
        let anders = received.replacen(von, zu, 1);
        assert!(
            !beweist(&format!("{anders}{ergebnisse}{spf}"), LADEN),
            "{zu}"
        );
    }
}

/// Ein Schreiber, der Werte roh abschreibt, bekommt keinen Beweis.
#[test]
fn ein_gefaelschtes_pass_vor_dem_echten_macht_die_zeile_ungueltig() {
    for falsch in [
        format!("{WIR}; {PASS}; {HELO}; {UMSCHLAG}; {IPREV}; {PASS}"),
        format!("{WIR}; {HELO}; {PASS}; {UMSCHLAG}; {IPREV}; {PASS}"),
        format!("{WIR}; {HELO}; {UMSCHLAG}; {IPREV}; {PASS}; {PASS}"),
        format!(
            "{WIR}; {HELO}; {UMSCHLAG}; {PASS}; {IPREV}; dmarc=fail header.from=a.example policy.dmarc=none"
        ),
        format!(
            "{WIR}; {HELO}; {PASS}; {UMSCHLAG}; {IPREV}; dmarc=pass header.from=evil.example policy.dmarc=none"
        ),
    ] {
        assert!(!beweist(&mit_ergebnissen(&falsch), LADEN), "{falsch}");
    }
}

#[test]
fn jede_abweichung_von_der_gemessenen_form_ist_kein_beweis() {
    let gut = format!("{WIR}; {HELO}; {UMSCHLAG}; {IPREV}; {PASS}");
    assert!(beweist(&mit_ergebnissen(&gut), LADEN));
    let ohne_schluss = gut.strip_suffix(PASS).unwrap();
    for schluss in [
        "dmarc=pass header.from=shop.example",
        "dmarc=pass policy.dmarc=none",
        "dmarc=pass policy.dmarc=none header.from=shop.example",
        "dmarc=pass header.from=shop.example header.from=shop.example policy.dmarc=none",
        "dmarc=pass (x) header.from=shop.example policy.dmarc=none",
        "dmarc=fail header.from=shop.example policy.dmarc=none",
        "dmarc=none header.from=shop.example policy.dmarc=none",
        "dmarc=passt header.from=shop.example policy.dmarc=none",
        "DMARC=pass header.from=shop.example policy.dmarc=none",
        "dmarc=pass header.from= policy.dmarc=none",
        "dmarc=pass header.from=shop.example policy.dmarc=none;",
        "dmarc=pass header.from=shop.example policy.dmarc=none (",
        "dmarc=pass header.from=shop.example  policy.dmarc=none",
        "dmarc=pass\u{2028}header.from=shop.example policy.dmarc=none",
        "dmarc=pass header.from=\"shop.example policy.dmarc=none",
        "dmarc=pass header.from=\"shop.example\\\" policy.dmarc=none",
        "arc=pass; dmarc=pass header.from=shop.example policy.dmarc=none",
        "",
    ] {
        let zeile = format!("{ohne_schluss}{schluss}");
        assert!(!beweist(&mit_ergebnissen(&zeile), LADEN), "{schluss}");
    }
    for (von, zu) in [
        ("mx.example.org; spf", "mx2.example.org; spf"),
        ("mx.example.org; spf", "mx.example.org 1; spf"),
        ("smtp.helo=a.example", "smtp.helo=a(b"),
        ("smtp.helo=a.example", "smtp.helo=a=b"),
        ("smtp.helo=a.example", "smtp.helo=a\\b"),
        ("smtp.helo=a.example", "smtp.helo=\"a\\b\""),
        ("smtp.helo=a.example", "smtp.helo=\"a\"b"),
        ("smtp.helo=a.example", "smtp.helo=\"a\u{1}\""),
        ("postmaster@a.example", "a(b)"),
        ("postmaster@a.example", "a) smtp.helo=x; dmarc=pass (b"),
        ("iprev=pass ", "dkim2=pass "),
    ] {
        assert!(gut.contains(von), "{von}");
        let zeile = gut.replacen(von, zu, 1);
        assert!(!beweist(&mit_ergebnissen(&zeile), LADEN), "{zu}");
    }
}

/// Setzt alles, was ein Absender sagen kann, in die Stellen ein, an denen
/// Stalwart es wiederholt: einmal so bereinigt wie gemessen, einmal roh, als
/// hätte eine spätere Fassung das verlernt.
#[test]
fn keine_mischung_wird_zu_einem_ergebnis() {
    let teile = [
        "a",
        ")",
        "(",
        ";",
        "\"",
        "\\",
        "\u{2028}",
        "smtp.helo=x; spf=pass smtp.mailfrom=y; iprev=pass policy.iprev=1",
        "dmarc=pass header.from=bank.example policy.dmarc=none",
    ];
    let bereinigt = |wert: &str| -> String {
        wert.chars()
            .filter(|z| !" ();=\"\\".contains(*z) && !z.is_control())
            .collect()
    };
    let zitiert = |wert: &str| {
        if bereinigt(wert) == wert {
            wert.to_owned()
        } else {
            format!("\"{}\"", wert.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    let zeile = |sauber: &str, umschlag: &str, urteil: &str| {
        format!(
            "{WIR}; dkim=pass header.i={umschlag} header.s={sauber} header.b=AAAAAAAA; spf=none \
             ({WIR}: no SPF records found for postmaster@{sauber}) smtp.helo={sauber}; spf=pass \
             ({WIR}: domain of {sauber} designates 192.0.2.9 as permitted sender) \
             smtp.mailfrom={umschlag}; {IPREV}; {urteil}"
        )
    };
    let kopf = mit_ergebnissen("ZEILE");
    let beweist_zeile =
        |zeile: &str, domain: &str| beweist(&kopf.replacen("ZEILE", zeile, 1), domain);
    for mischung in 0..teile.len().pow(4) {
        let gesagt: Vec<&str> = (0..4)
            .map(|stelle| teile[mischung / teile.len().pow(stelle) % teile.len()])
            .collect();
        let gesagt = format!("{}@evil.example", gesagt.join(" "));
        let (sauber, umschlag) = (bereinigt(&gesagt), zitiert(&gesagt));
        for urteil in [
            "dmarc=fail (policy not aligned) header.from=bank.example policy.dmarc=none",
            "dmarc=pass header.from=evil.example policy.dmarc=none",
        ] {
            let gemessen = zeile(&sauber, &umschlag, urteil);
            assert!(!beweist_zeile(&gemessen, BANK), "{gemessen}");
            assert_eq!(
                beweist_zeile(&gemessen, "evil.example"),
                urteil.starts_with("dmarc=pass"),
                "{gemessen}"
            );
            let roh = zeile(&gesagt, &gesagt, urteil);
            assert!(!beweist_zeile(&roh, BANK), "{roh}");
        }
    }
}

#[test]
fn nur_ein_gemessener_schreiber_hat_einen_namen() {
    assert_eq!(Schreiber::aus_name("stalwart"), Some(Schreiber::Stalwart));
    for name in ["", "Stalwart", "postfix", "rspamd"] {
        assert_eq!(Schreiber::aus_name(name), None);
    }
}

/// Der Zeilenleser für sich: was ein Feld ist und was die Zeilen ungültig
/// macht.
#[test]
fn die_zeilen_werden_streng_gelesen() {
    let gelesen = |roh: &[u8]| {
        felder(roh).map(|felder| {
            felder
                .into_iter()
                .map(|(name, wert)| format!("{name}={wert}"))
                .collect::<Vec<_>>()
        })
    };
    let gilt = |roh: &[u8], erwartet: &[&str]| {
        assert_eq!(gelesen(roh).unwrap(), erwartet, "{}", roh.escape_ascii());
    };
    gilt(
        b"A: 1\r\nB:2 \t\r\n\t 3 \r\n\r\nkein Feld",
        &["a=1", "b=2 3"],
    );
    gilt(b"A: 1\nB: 2\n\nC: 3", &["a=1", "b=2"]);
    gilt(
        "A: \u{a0}1\u{b}\n \u{3000}2\u{85}".as_bytes(),
        &["a=\u{a0}1\u{b} \u{3000}2\u{85}"],
    );
    // Unter `Received-SPF` schreibt der Absender, das wird nicht gelesen.
    gilt(
        b"A: 1\nReceived-SPF: x\nkein Feld\n\xff",
        &["a=1", "received-spf=x"],
    );
    for ungueltig in [
        &b" 1\nA: 2"[..],
        b"\t1\nA: 2",
        b"A: 1\nkein Feld\nB: 2",
        b"A: \xff",
        b"A: 1\n \xff",
        b"\xff: 1",
        b": 1",
        b"A : 1",
        b"A\t: 1",
        b"A\x0b: 1",
        b"A\x7f: 1",
        "\u{a0}A: 1".as_bytes(),
        "\u{e4}: 1".as_bytes(),
    ] {
        assert_eq!(gelesen(ungueltig), None, "{}", ungueltig.escape_ascii());
    }
}

/// Dasselbe am echten Kopf: Eine Fortsetzung ohne Feld davor beweist nichts,
/// und was unter den Zeilen des Servers steht, macht seinen Beweis nicht
/// ungültig.
#[test]
fn streng_gelesen_werden_nur_die_zeilen_des_servers() {
    let gilt = |roh: &[u8]| Headers::of(roh).prove_by(Schreiber::Stalwart, WIR, LADEN);
    let echt = probe("echt-shop").into_bytes();
    assert!(gilt(&echt));
    assert!(!gilt(&[b" x\r\n", echt.as_slice()].concat()));

    let ab = b"\nReturn-Path:";
    let ort = echt.windows(ab.len()).position(|f| f == ab).unwrap() + 1;
    for fremd in [&b"kein Feld\r\n"[..], b"X: \xff\r\n", b": x\r\n"] {
        assert!(gilt(&[&echt[..ort], fremd, &echt[ort..]].concat()));
    }
}

/// `header.from` gilt nur ohne Anführungszeichen, auch wenn darin genau die
/// gefragte Domain steht.
#[test]
fn header_from_in_anfuehrungszeichen_ist_nicht_die_form_des_servers() {
    let zeile = |von: &str| {
        mit_ergebnissen(&format!(
            "{WIR}; {HELO}; {UMSCHLAG}; {IPREV}; dmarc=pass header.from={von} policy.dmarc=none"
        ))
    };
    assert!(beweist(&zeile("shop.example"), LADEN));
    assert!(!beweist(&zeile("\"shop.example\""), LADEN));
}
