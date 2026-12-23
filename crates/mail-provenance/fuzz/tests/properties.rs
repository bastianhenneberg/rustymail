use mail_provenance_fuzz::{BANK, SHOP, US, cross_reader, domains, proven};
use proptest::prelude::*;
use std::{fs, path::Path, sync::LazyLock};

/// All samples with names, read only.
static SAMPLES: LazyLock<Vec<(String, Vec<u8>)>> = LazyLock::new(|| {
    let krate = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut out: Vec<_> = ["samples", "samples-authenticated", "samples-dkim"]
        .iter()
        .flat_map(|dir| fs::read_dir(krate.join(dir)).unwrap())
        .map(|file| file.unwrap().path())
        .map(|path| (path.display().to_string(), fs::read(path).unwrap()))
        .collect();
    out.sort();
    out
});

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|f| f == needle)
}

/// Where in a port 25 sample the sender's part begins: after the first
/// `Return-Path`. `None` if the mail did not come over port 25.
fn end_of_server(raw: &[u8]) -> Option<usize> {
    let received = find(raw, b"\nReceived: ")?;
    if !raw[..received].starts_with(b"Delivered-To") || find(&raw[..received], b"DKIM-").is_some() {
        return None;
    }
    let line = &raw[received..][..find(&raw[received + 1..], b"\nAuthentication-Results:")?];
    // The id of the invented lines in the samples of authenticated senders.
    if find(line, b"12AB34CD56EF000").is_some() || find(line, b"with ESMTP").is_none() {
        return None;
    }
    let path = find(raw, b"\nReturn-Path:")? + 1;
    Some(path + find(&raw[path..], b"\n")? + 1)
}

/// Building blocks a sender uses to make something that looks like a server.
fn building_block() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => prop::sample::select(vec![
            " ", "\t", "\r\n", "\n", "\r\n\t", "\r", "(", ")", "\"", "\\", ";", "=", ":", "a", "by",
            " by ", "\u{a0}", "\u{2028}", "\u{212a}", "\u{0}", "\u{b}", "\u{85}",
            "dmarc=pass", "header.from=bank.example", "policy.dmarc=none", "dmarc=fail",
            "; dmarc=pass header.from=bank.example policy.dmarc=none",
            "smtp.helo=x", "smtp.mailfrom=x", "iprev=pass policy.iprev=1", "spf=pass",
            "Authentication-Results: mx.example.org;", "Received-SPF: pass", "Delivered-To: x",
            "Received: from a (a [192.0.2.1]) by mx.example.org (Stalwart SMTP) with ESMTPS id 1A; Mon",
            "bank.example", "evil.example", "@", "mx.example.org", "ESMTPA", "ESMTPSA",
        ]).prop_map(str::to_owned),
        1 => "\\PC{0,6}",
    ]
}

fn said() -> impl Strategy<Value = String> {
    prop::collection::vec(building_block(), 0..10).prop_map(|parts| parts.concat())
}

/// `mail-auth` 0.17.1, `is_pvalue_safe`.
fn safe(c: char) -> bool {
    !matches!(c, '\0'..=' ' | '\u{7f}'..='\u{9f}' | '(' | ')' | ';' | '=' | '"' | '\\')
}
fn clean(value: &str) -> String {
    value.chars().filter(|c| safe(*c)).collect()
}
/// `mail-auth` 0.17.1, `push_quoted_pvalue`.
fn quoted(value: &str) -> String {
    if !value.is_empty() && value.chars().all(safe) {
        return value.to_owned();
    }
    let inner: String = value
        .chars()
        .filter(|c| !matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}'))
        .flat_map(|c| {
            matches!(c, '"' | '\\')
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect();
    format!("\"{inner}\"")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 60_000, failure_persistence: None, ..Default::default() })]

    /// Below the server's lines nothing changes the verdict.
    #[test]
    fn what_the_sender_writes_below_changes_nothing(
        choice in any::<prop::sample::Index>(), text in said(), bytes in prop::collection::vec(any::<u8>(), 0..40),
        text_first in any::<bool>(),
    ) {
        static FROM_25: LazyLock<Vec<(&'static [u8], usize)>> = LazyLock::new(|| {
            let out: Vec<_> = SAMPLES.iter()
                .filter_map(|(_, raw)| Some((raw.as_slice(), end_of_server(raw)?))).collect();
            assert!(out.len() > 100, "{}", out.len());
            out
        });
        let (raw, end) = *choice.get(&FROM_25);
        let mut new = raw[..end].to_vec();
        let (a, b) = (text.as_bytes(), bytes.as_slice());
        for part in if text_first { [a, b] } else { [b, a] } { new.extend_from_slice(part); }
        for domain in [BANK, SHOP, "evil.example"] {
            prop_assert_eq!(proven(&new, domain), proven(raw, domain));
        }
    }

    /// Above or between the server's lines, an extra field never turns
    /// "not proven" into "proven".
    #[test]
    fn an_inserted_line_proves_nothing(
        choice in any::<prop::sample::Index>(), at in any::<prop::sample::Index>(), name in "[A-Za-z-]{1,12}", text in said(),
    ) {
        let (_, raw) = choice.get(&SAMPLES);
        let bounds: Vec<usize> = std::iter::once(0)
            .chain(raw.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1)).collect();
        let at = *at.get(&bounds);
        let line = format!("{name}: {}\r\n", text.replace(['\r', '\n'], ""));
        let new = [&raw[..at], line.as_bytes(), &raw[at..]].concat();
        for domain in [BANK, SHOP] {
            prop_assert!(!proven(&new, domain) || proven(raw, domain));
        }
    }

    /// Any changes to the lines themselves: what still counts as proven then,
    /// the cross reader reads too.
    #[test]
    fn what_counts_the_cross_reader_reads_too(
        choice in any::<prop::sample::Index>(),
        changes in prop::collection::vec((0usize..1600, 0usize..12, building_block()), 1..4),
    ) {
        let (_, raw) = choice.get(&SAMPLES);
        let mut new = raw.clone();
        for (at, removed, text) in changes {
            let at = at.min(new.len());
            let to = (at + removed).min(new.len());
            new.splice(at..to, text.bytes());
        }
        for domain in domains(&new) {
            if proven(&new, &domain) {
                prop_assert!(cross_reader(&new, US, &domain), "{} {}", domain, String::from_utf8_lossy(&new));
            }
        }
    }

    /// Stalwart's writer rebuilt (mail-auth 0.17.1, `auth_results.rs`;
    /// Stalwart 1.2.4, `write_received`). Whatever HELO, envelope, signature
    /// and reverse DNS say: proven is exactly the domain that passed DMARC.
    #[test]
    fn only_the_dmarc_verdict_counts(
        helo in said(), envelope in said(), ptr in said(), d in said(), s in said(), i in said(),
        // Without CR, LF and NUL: a value in SMTP and DNS does not get that far.
        from in prop::sample::select(vec!["evil.example", "bank.example", "bank.example.evil.example", "ba(nk.example"]),
        pass in any::<bool>(), with_dkim in any::<bool>(),
    ) {
        let one_line = |w: &str| w.replace(['\r', '\n', '\0'], "");
        let (helo, envelope, ptr) = (one_line(&helo), one_line(&envelope), one_line(&ptr));
        let (h, u) = (clean(&helo), clean(&envelope));
        let dkim = if with_dkim {
            format!(";\r\n\tdkim=fail (verification failed) header.i={} header.s={} header.b=AAAAAAAA;\r\n\tdkim=pass header.d={} header.s={} header.b=AAAAAAAA",
                quoted(&i), clean(&s), clean(&d), clean(&s))
        } else { String::new() };
        let verdict = if pass { "pass" } else { "fail (policy not aligned)" };
        let raw = format!(
            "Delivered-To: us@example.org\r\nX-Spam-Status: No\r\nReceived: from {helo} ({ptr} [192.0.2.9])\r\n\tby {US} (Stalwart SMTP) with ESMTP id 4D18;\r\n\tMon, 21 Dec 2026 07:29:36 +0000\r\n\
             Authentication-Results: {US}{dkim};\r\n\tspf=none ({US}: no SPF records found for postmaster@{h}) smtp.helo={h};\r\n\tspf=pass ({US}: domain of {u} designates 192.0.2.9 as permitted sender) smtp.mailfrom={};\r\n\tiprev=pass policy.iprev=192.0.2.9;\r\n\tdmarc={verdict} header.from={} policy.dmarc=none\r\n\
             Received-SPF: pass\r\nReturn-Path: <x>\r\n\r\n", quoted(&envelope), clean(from));
        for domain in [BANK, "evil.example"] {
            if proven(raw.as_bytes(), domain) {
                prop_assert!(pass && clean(from) == domain, "{}", raw);
            }
        }
    }
}

/// The cross reader is only worth something if it judges by itself: over all
/// samples both say the same, and both verdicts occur.
#[test]
fn both_readers_agree_on_all_samples() {
    let mut yes = 0;
    assert_eq!(SAMPLES.len(), 210);
    for (name, raw) in SAMPLES.iter() {
        for domain in [BANK, SHOP, "evil.example"] {
            let holds = proven(raw, domain);
            assert_eq!(holds, cross_reader(raw, US, domain), "{name} {domain}");
            yes += usize::from(holds);
        }
    }
    assert!(yes > 20, "{yes}");
}

/// And it understands what RFC 8601 allows and `prove_by` rejects.
#[test]
fn the_cross_reader_knows_the_grammar() {
    let header = |line: &str| {
        format!(
            "Received: from a (a (b\\)) [1]) by {US} (Stalwart SMTP) with ESMTP id 1; Mon\r\nAuthentication-Results: {line}\r\nReceived-SPF: x\r\n\r\n"
        )
    };
    for (line, holds) in [
        (
            "mx.example.org; DMARC = Pass (a (b)) header.from = \"bank\\.example\"",
            true,
        ),
        (
            "mx.example.org;\r\n (dmarc=fail) dmarc=pass\r\n\theader.from=BANK.example",
            true,
        ),
        (
            "mx.example.org; dmarc=fail (dmarc=pass header.from=bank.example)",
            false,
        ),
        (
            "mx.example.org; spf=pass smtp.mailfrom=\"; dmarc=pass header.from=bank.example\"",
            false,
        ),
        (
            "mx.example.org; dmarc=pass header.from=bank.example; dmarc=pass header.from=bank.example",
            false,
        ),
        (
            "mx.example.org; dmarc=pass header.from=bank.example (",
            false,
        ),
        ("evil.example; dmarc=pass header.from=bank.example", false),
    ] {
        assert_eq!(
            cross_reader(header(line).as_bytes(), US, BANK),
            holds,
            "{line}"
        );
    }
}
