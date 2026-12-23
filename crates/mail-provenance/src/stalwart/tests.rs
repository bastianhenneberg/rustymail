use super::*;
use std::{collections::BTreeMap, fs, path::Path};

const US: &str = "mx.example.org";
const BANK: &str = "bank.example";
const SHOP: &str = "shop.example";

/// The headers Stalwart 1.2.4 wrote in its own container, one per delivery.
fn samples() -> BTreeMap<String, Vec<u8>> {
    samples_in("samples")
}

fn samples_in(dir: &str) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(dir))
        .unwrap()
        .map(|file| file.unwrap().path())
        .map(|path| {
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            (name, fs::read(path).unwrap())
        })
        .collect()
}

fn sample(name: &str) -> String {
    String::from_utf8(samples().remove(name).unwrap()).unwrap()
}

fn proves(header: &str, domain: &str) -> bool {
    Headers::of(header.as_bytes()).prove_by(Writer::Stalwart, US, domain)
}

/// A real header whose results line is replaced by `line`.
fn with_results(line: &str) -> String {
    let real = sample("real-shop");
    let (above, rest) = real.split_once("Authentication-Results:").unwrap();
    let (_, below) = rest.split_once("Received-SPF:").unwrap();
    format!("{above}Authentication-Results: {line}\r\nReceived-SPF:{below}")
}

const HELO: &str = "spf=pass (mx.example.org: domain of postmaster@a.example designates \
     192.0.2.1 as permitted sender) smtp.helo=a.example";
const ENVELOPE: &str = "spf=pass (mx.example.org: domain of a@a.example designates 192.0.2.1 \
     as permitted sender) smtp.mailfrom=a@a.example";
const IPREV: &str = "iprev=pass policy.iprev=192.0.2.1";
const PASS: &str = "dmarc=pass header.from=shop.example policy.dmarc=quarantine";

#[test]
fn real_mails_prove_their_sender() {
    for name in [
        "real-shop",
        "real-empty-sender",
        "dkimok-real",
        "dkimok-real-foreign-envelope",
        "tls-real",
        "ipv6-real",
    ] {
        let header = sample(name);
        assert!(proves(&header, SHOP), "{name}");
        assert!(proves(&header, "SHOP.example"), "{name}");
        for foreign in [BANK, "", "example", "shop.example.evil.example"] {
            assert!(!proves(&header, foreign), "{name} {foreign}");
        }
        assert!(
            !Headers::of(header.as_bytes()).prove(US, SHOP),
            "{name}: without a named writer the old rule applies"
        );
        let other = Headers::of(header.as_bytes());
        assert!(!other.prove_by(Writer::Stalwart, "mx2.example.org", SHOP));
    }
}

/// The real server's line, names replaced.
#[test]
fn the_form_of_the_real_server_counts() {
    assert!(proves(
        &with_results(
            "mx.example.org; dkim=pass header.d=shop.example header.s=protonmail2 \
             header.b=KnmtAhcA; spf=pass (mx.example.org: domain of \
             postmaster@mail-24430.shop.example designates 192.0.2.30 as permitted sender) \
             smtp.helo=mail-24430.shop.example; spf=pass (mx.example.org: domain of \
             anna@shop.example designates 192.0.2.30 as permitted sender) \
             smtp.mailfrom=anna@shop.example; iprev=pass policy.iprev=192.0.2.30; dmarc=pass \
             header.from=shop.example policy.dmarc=quarantine"
        ),
        SHOP
    ));
}

/// Every delivery poses as bank.example in `From` or hides it somewhere. Only
/// someone with an account on the server who is not signed may pass:
/// precondition 2.
#[test]
fn no_attack_from_the_container_proves_bank_example() {
    let samples = samples();
    assert_eq!(samples.len(), 124, "a sample is missing or new");
    let proven: Vec<&str> = samples
        .iter()
        .filter(|(_, header)| Headers::of(header).prove_by(Writer::Stalwart, US, BANK))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(proven, ["colleague-full"]);
}

/// What the envelope, HELO or the signature say changes nothing either, when
/// DMARC really passed for the attacker's domain.
#[test]
fn a_real_pass_only_counts_for_its_own_domain() {
    let mut checked = 0;
    for (name, header) in samples() {
        let Ok(header) = String::from_utf8(header) else {
            continue;
        };
        let passed = header.replacen(
            "dmarc=fail (policy not aligned) header.from=bank.example",
            "dmarc=pass header.from=evil.example",
            1,
        );
        if passed == header {
            continue;
        }
        checked += 1;
        assert!(!proves(&passed, BANK), "{name}");
    }
    assert!(checked > 80, "{checked}");
    let envelope = sample("mailfrom-04").replacen(
        "dmarc=fail (policy not aligned) header.from=bank.example",
        "dmarc=pass header.from=evil.example",
        1,
    );
    assert!(envelope.contains(r#"smtp.mailfrom="a\"; dmarc=pass"#));
    assert!(
        proves(&envelope, "evil.example"),
        "quotes and escapes are read, not feared"
    );
}

#[test]
fn an_account_holder_gives_itself_away_by_signature_or_return_path() {
    for name in [
        "colleague-signed",
        "colleague-AR-and-Received",
        "colleague-sieve",
        "colleague-sieve-empty",
    ] {
        assert!(!proves(&sample(name), BANK), "{name}");
    }
    let full = sample("colleague-full");
    for (from, to) in [
        ("ESMTPS id", "ESMTPSA id"),
        ("ESMTPS id", "ESMTPA id"),
        ("ESMTPS id", "LMTP id"),
    ] {
        assert!(!proves(&full.replace(from, to), BANK), "{to}");
    }
}

/// Someone with an account on the server brings `Received` and results along:
/// over 465, 587, JMAP and a redirect via Sieve. `before` is the server's
/// default, `after` has `addReceivedHeader` set to `true`.
#[test]
fn with_own_received_no_account_on_the_server_forges() {
    let proven = |run: &str, domain: &str| -> Vec<String> {
        samples_in("samples-authenticated")
            .iter()
            .filter_map(|(name, header)| Some((name.strip_prefix(run)?, header)))
            .filter(|(_, header)| Headers::of(header).prove_by(Writer::Stalwart, US, domain))
            .map(|(name, _)| name.to_owned())
            .collect()
    };
    assert_eq!(samples_in("samples-authenticated").len(), 36);
    assert_eq!(
        proven("before-", BANK),
        [
            "465",
            "465-helo-bracket",
            "465-helo-tab",
            "587-starttls",
            "jmap"
        ],
        "the gap without DKIM and without the server setting"
    );
    // Without DKIM and with it: the signature is not needed for this.
    assert!(proven("after-", BANK).is_empty());
    assert_eq!(proven("before-", SHOP), ["real-25"]);
    assert_eq!(proven("after-", SHOP), ["dkim-real-25", "real-25"]);
}

/// The server without `addReceivedHeader`, as it is configured: only the
/// `DKIM-Signature` keeps an account from posing as bank.example. Every forgery
/// exists twice, without and with a key.
#[test]
fn with_dkim_no_account_on_the_server_forges() {
    let samples = samples_in("samples-dkim");
    assert_eq!(samples.len(), 50);
    let holds = |header: &[u8], domain| Headers::of(header).prove_by(Writer::Stalwart, US, domain);
    let (mut forgeries, mut open) = (0, 0);
    for (name, with) in &samples {
        let Some(route) = name.strip_prefix("with-dkim-") else {
            continue;
        };
        let without = &samples[&format!("without-dkim-{route}")];
        if route == "real-25" {
            assert!(holds(with, SHOP) && holds(without, SHOP));
            continue;
        }
        // The second domain has no key in the second run either.
        if route.starts_with("second-domain-") {
            assert!(holds(with, BANK) && holds(without, BANK), "{route}");
            continue;
        }
        forgeries += 1;
        open += usize::from(holds(without, BANK));
        assert!(!holds(with, BANK), "{route}");
    }
    // Without a key 16 pass. The rest: 3 for the old rule, 2 via Sieve.
    assert_eq!((forgeries, open), (21, 16));
}

/// The remaining risk, recorded: a key that is no longer active protects as
/// little as none.
#[test]
fn a_disabled_key_does_not_protect() {
    let samples = samples_in("samples-dkim");
    let holds = |name: &str| Headers::of(&samples[name]).prove_by(Writer::Stalwart, US, BANK);
    assert!(!holds("key-active"));
    assert!(holds("key-disabled"));
}

#[test]
fn an_authenticated_delivery_is_never_proven() {
    let real = sample("tls-real");
    assert!(proves(&real, SHOP));
    for authenticated in [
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
        let line = format!("with {authenticated} id ");
        let header = real.replacen("with ESMTPS id ", &line, 1);
        assert_ne!(header, real);
        assert!(!proves(&header, SHOP), "{authenticated}");
        // Not even when everything real follows below once more.
        let received = header.find("Received: ").unwrap();
        let results = header.find("Authentication-Results: ").unwrap();
        let above = format!("{}{real}", &header[received..results]);
        assert!(!proves(&above, SHOP), "{authenticated}");
    }
}

/// The old rule reads above the `Received`, and on a Stalwart the server never
/// writes there, but an authenticated sender does. So a Stalwart must never be
/// configured without a named writer.
#[test]
fn without_a_named_writer_an_account_on_the_server_forges() {
    let header = sample("colleague-old-rule");
    assert!(header.contains("DKIM-Signature:"));
    assert!(Headers::of(header.as_bytes()).prove(US, BANK));
    assert!(!proves(&header, BANK));
}

#[test]
fn only_the_server_fields_in_their_order_count() {
    let real = sample("real-shop");
    let field = |name: &str| {
        let start = real.find(name).unwrap();
        let len = real[start..]
            .match_indices("\r\n")
            .find(|(end, _)| !real[start + end + 2..].starts_with('\t'))
            .unwrap()
            .0;
        real[start..start + len + 2].to_owned()
    };
    let (received, results, spf) = (
        field("Received: "),
        field("Authentication-Results: "),
        field("Received-SPF: "),
    );
    let good = format!("{received}{results}{spf}");
    assert!(proves(&good, SHOP));
    assert!(proves(
        &format!("X-Original-To: a@example.org\r\n{good}"),
        SHOP
    ));
    for bad in [
        format!("{results}{received}{spf}"),
        format!("{results}{spf}"),
        format!("{received}{results}"),
        format!("{received}{spf}{results}"),
        format!("{received}Subject: x\r\n{results}{spf}"),
        format!("{received}{received}{results}{spf}"),
        format!("Subject: x\r\n{good}"),
        format!("Return-Path: <a@b.example>\r\n{good}"),
        format!("DKIM-Signature: v=1\r\n{good}"),
        format!("{received}{}\t; {PASS}\r\n{spf}", results),
        String::new(),
    ] {
        assert!(!proves(&bad, SHOP), "{bad}");
    }
    for (from, to) in [
        ("(Stalwart SMTP)", "(Postfix)"),
        ("by mx.example.org", "by mx2.example.org"),
        ("by mx.example.org", "by mx.example.org.evil.example"),
        (" id 4D", " id x4D"),
        ("from out.shop.example", "from \"out.shop.example"),
        ("from out.shop.example", "from a;b"),
        ("from out.shop.example", "from a by mx.example.org"),
    ] {
        assert!(received.contains(from), "{from}");
        let changed = received.replacen(from, to, 1);
        assert!(!proves(&format!("{changed}{results}{spf}"), SHOP), "{to}");
    }
}

/// A writer that copies values raw gets no proof.
#[test]
fn a_forged_pass_before_the_real_one_invalidates_the_line() {
    for forged in [
        format!("{US}; {PASS}; {HELO}; {ENVELOPE}; {IPREV}; {PASS}"),
        format!("{US}; {HELO}; {PASS}; {ENVELOPE}; {IPREV}; {PASS}"),
        format!("{US}; {HELO}; {ENVELOPE}; {IPREV}; {PASS}; {PASS}"),
        format!(
            "{US}; {HELO}; {ENVELOPE}; {PASS}; {IPREV}; dmarc=fail header.from=a.example policy.dmarc=none"
        ),
        format!(
            "{US}; {HELO}; {PASS}; {ENVELOPE}; {IPREV}; dmarc=pass header.from=evil.example policy.dmarc=none"
        ),
    ] {
        assert!(!proves(&with_results(&forged), SHOP), "{forged}");
    }
}

#[test]
fn every_deviation_from_the_measured_form_is_no_proof() {
    let good = format!("{US}; {HELO}; {ENVELOPE}; {IPREV}; {PASS}");
    assert!(proves(&with_results(&good), SHOP));
    let without_end = good.strip_suffix(PASS).unwrap();
    for end in [
        "dmarc=pass header.from=shop.example",
        "dmarc=pass policy.dmarc=none",
        "dmarc=pass policy.dmarc=none header.from=shop.example",
        "dmarc=pass header.from=shop.example header.from=shop.example policy.dmarc=none",
        "dmarc=pass (x) header.from=shop.example policy.dmarc=none",
        "dmarc=fail header.from=shop.example policy.dmarc=none",
        "dmarc=none header.from=shop.example policy.dmarc=none",
        "dmarc=passed header.from=shop.example policy.dmarc=none",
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
        let line = format!("{without_end}{end}");
        assert!(!proves(&with_results(&line), SHOP), "{end}");
    }
    for (from, to) in [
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
        assert!(good.contains(from), "{from}");
        let line = good.replacen(from, to, 1);
        assert!(!proves(&with_results(&line), SHOP), "{to}");
    }
}

/// Puts everything a sender can say into the places where Stalwart repeats it:
/// once sanitized as measured, once raw, as if a later version had forgotten
/// how.
#[test]
fn no_mixture_becomes_a_result() {
    let parts = [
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
    let sanitized = |value: &str| -> String {
        value
            .chars()
            .filter(|c| !" ();=\"\\".contains(*c) && !c.is_control())
            .collect()
    };
    let quoted = |value: &str| {
        if sanitized(value) == value {
            value.to_owned()
        } else {
            format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    let line = |clean: &str, envelope: &str, verdict: &str| {
        format!(
            "{US}; dkim=pass header.i={envelope} header.s={clean} header.b=AAAAAAAA; spf=none \
             ({US}: no SPF records found for postmaster@{clean}) smtp.helo={clean}; spf=pass \
             ({US}: domain of {clean} designates 192.0.2.9 as permitted sender) \
             smtp.mailfrom={envelope}; {IPREV}; {verdict}"
        )
    };
    let header = with_results("LINE");
    let line_proves = |line: &str, domain: &str| proves(&header.replacen("LINE", line, 1), domain);
    for mixture in 0..parts.len().pow(4) {
        let said: Vec<&str> = (0..4)
            .map(|place| parts[mixture / parts.len().pow(place) % parts.len()])
            .collect();
        let said = format!("{}@evil.example", said.join(" "));
        let (clean, envelope) = (sanitized(&said), quoted(&said));
        for verdict in [
            "dmarc=fail (policy not aligned) header.from=bank.example policy.dmarc=none",
            "dmarc=pass header.from=evil.example policy.dmarc=none",
        ] {
            let measured = line(&clean, &envelope, verdict);
            assert!(!line_proves(&measured, BANK), "{measured}");
            assert_eq!(
                line_proves(&measured, "evil.example"),
                verdict.starts_with("dmarc=pass"),
                "{measured}"
            );
            let raw = line(&said, &said, verdict);
            assert!(!line_proves(&raw, BANK), "{raw}");
        }
    }
}

#[test]
fn only_a_measured_writer_has_a_name() {
    assert_eq!(Writer::from_name("stalwart"), Some(Writer::Stalwart));
    for name in ["", "Stalwart", "postfix", "rspamd"] {
        assert_eq!(Writer::from_name(name), None);
    }
}

/// The line reader on its own: what a field is and what makes the lines
/// invalid.
#[test]
fn the_lines_are_read_strictly() {
    let read = |raw: &[u8]| {
        fields(raw).map(|fields| {
            fields
                .into_iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
        })
    };
    let holds = |raw: &[u8], expected: &[&str]| {
        assert_eq!(read(raw).unwrap(), expected, "{}", raw.escape_ascii());
    };
    holds(
        b"A: 1\r\nB:2 \t\r\n\t 3 \r\n\r\nno field",
        &["a=1", "b=2 3"],
    );
    holds(b"A: 1\nB: 2\n\nC: 3", &["a=1", "b=2"]);
    holds(
        "A: \u{a0}1\u{b}\n \u{3000}2\u{85}".as_bytes(),
        &["a=\u{a0}1\u{b} \u{3000}2\u{85}"],
    );
    // Below `Received-SPF` the sender writes; that is not read.
    holds(
        b"A: 1\nReceived-SPF: x\nno field\n\xff",
        &["a=1", "received-spf=x"],
    );
    for invalid in [
        &b" 1\nA: 2"[..],
        b"\t1\nA: 2",
        b"A: 1\nno field\nB: 2",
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
        assert_eq!(read(invalid), None, "{}", invalid.escape_ascii());
    }
}

/// The same on the real header: a continuation without a field before it
/// proves nothing, and what stands below the server's lines does not
/// invalidate its proof.
#[test]
fn only_the_server_lines_are_read_strictly() {
    let holds = |raw: &[u8]| Headers::of(raw).prove_by(Writer::Stalwart, US, SHOP);
    let real = sample("real-shop").into_bytes();
    assert!(holds(&real));
    assert!(!holds(&[b" x\r\n", real.as_slice()].concat()));

    let from = b"\nReturn-Path:";
    let at = real.windows(from.len()).position(|f| f == from).unwrap() + 1;
    for foreign in [&b"no field\r\n"[..], b"X: \xff\r\n", b": x\r\n"] {
        assert!(holds(&[&real[..at], foreign, &real[at..]].concat()));
    }
}

/// `header.from` only counts without quotes, even when exactly the asked
/// domain stands inside them.
#[test]
fn header_from_in_quotes_is_not_the_server_form() {
    let line = |from: &str| {
        with_results(&format!(
            "{US}; {HELO}; {ENVELOPE}; {IPREV}; dmarc=pass header.from={from} policy.dmarc=none"
        ))
    };
    assert!(proves(&line("shop.example"), SHOP));
    assert!(!proves(&line("\"shop.example\""), SHOP));
}
