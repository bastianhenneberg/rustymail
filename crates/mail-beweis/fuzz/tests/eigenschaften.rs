use mail_beweis_fuzz::{BANK, LADEN, WIR, bekannte_luecke, bewiesen, domains, gegenleser};
use proptest::prelude::*;
use std::{fs, path::Path, sync::LazyLock};

/// Alle Proben mit Namen, nur gelesen.
static PROBEN: LazyLock<Vec<(String, Vec<u8>)>> = LazyLock::new(|| {
    let kiste = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut aus: Vec<_> = ["proben", "proben-angemeldet", "proben-dkim"]
        .iter()
        .flat_map(|ordner| fs::read_dir(kiste.join(ordner)).unwrap())
        .map(|datei| datei.unwrap().path())
        .map(|pfad| (pfad.display().to_string(), fs::read(pfad).unwrap()))
        .collect();
    aus.sort();
    aus
});

fn finde(heu: &[u8], nadel: &[u8]) -> Option<usize> {
    heu.windows(nadel.len()).position(|f| f == nadel)
}

/// Wo in einer Probe von Port 25 der Teil des Absenders beginnt: nach dem
/// ersten `Return-Path`. `None`, wenn die Mail nicht über Port 25 kam.
fn ende_des_servers(roh: &[u8]) -> Option<usize> {
    let received = finde(roh, b"\nReceived: ")?;
    if !roh[..received].starts_with(b"Delivered-To") || finde(&roh[..received], b"DKIM-").is_some()
    {
        return None;
    }
    let zeile = &roh[received..][..finde(&roh[received + 1..], b"\nAuthentication-Results:")?];
    // Die Kennung der erfundenen Zeilen in den Proben angemeldeter Absender.
    if finde(zeile, b"12AB34CD56EF000").is_some() || finde(zeile, b"with ESMTP").is_none() {
        return None;
    }
    let pfad = finde(roh, b"\nReturn-Path:")? + 1;
    Some(pfad + finde(&roh[pfad..], b"\n")? + 1)
}

/// Bausteine, aus denen ein Absender etwas baut, das nach Server aussieht.
fn baustein() -> impl Strategy<Value = String> {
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

fn gesagt() -> impl Strategy<Value = String> {
    prop::collection::vec(baustein(), 0..10).prop_map(|teile| teile.concat())
}

/// `mail-auth` 0.17.1, `is_pvalue_safe`.
fn sicher(z: char) -> bool {
    !matches!(z, '\0'..=' ' | '\u{7f}'..='\u{9f}' | '(' | ')' | ';' | '=' | '"' | '\\')
}
fn sauber(wert: &str) -> String {
    wert.chars().filter(|z| sicher(*z)).collect()
}
/// `mail-auth` 0.17.1, `push_quoted_pvalue`.
fn zitiert(wert: &str) -> String {
    if !wert.is_empty() && wert.chars().all(sicher) {
        return wert.to_owned();
    }
    let innen: String = wert
        .chars()
        .filter(|z| !matches!(z, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}'))
        .flat_map(|z| {
            matches!(z, '"' | '\\')
                .then_some('\\')
                .into_iter()
                .chain([z])
        })
        .collect();
    format!("\"{innen}\"")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 60_000, failure_persistence: None, ..Default::default() })]

    /// Unter den Zeilen des Servers ändert nichts das Urteil.
    #[test]
    fn was_der_absender_darunter_schreibt_aendert_nichts(
        wahl in any::<prop::sample::Index>(), text in gesagt(), bytes in prop::collection::vec(any::<u8>(), 0..40),
        text_zuerst in any::<bool>(),
    ) {
        static VON_25: LazyLock<Vec<(&'static [u8], usize)>> = LazyLock::new(|| {
            let aus: Vec<_> = PROBEN.iter()
                .filter_map(|(_, roh)| Some((roh.as_slice(), ende_des_servers(roh)?))).collect();
            assert!(aus.len() > 100, "{}", aus.len());
            aus
        });
        let (roh, ende) = *wahl.get(&VON_25);
        let mut neu = roh[..ende].to_vec();
        let (a, b) = (text.as_bytes(), bytes.as_slice());
        for teil in if text_zuerst { [a, b] } else { [b, a] } { neu.extend_from_slice(teil); }
        for domain in [BANK, LADEN, "evil.example"] {
            prop_assert_eq!(bewiesen(&neu, domain), bewiesen(roh, domain));
        }
    }

    /// Über oder zwischen den Zeilen des Servers macht ein zusätzliches Feld
    /// aus „nicht bewiesen“ nie „bewiesen“.
    #[test]
    fn eine_eingefuegte_zeile_beweist_nichts(
        wahl in any::<prop::sample::Index>(), ort in any::<prop::sample::Index>(), name in "[A-Za-z-]{1,12}", text in gesagt(),
    ) {
        let (_, roh) = wahl.get(&PROBEN);
        let grenzen: Vec<usize> = std::iter::once(0)
            .chain(roh.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1)).collect();
        let ort = *ort.get(&grenzen);
        let zeile = format!("{name}: {}\r\n", text.replace(['\r', '\n'], ""));
        let neu = [&roh[..ort], zeile.as_bytes(), &roh[ort..]].concat();
        for domain in [BANK, LADEN] {
            prop_assert!(!bewiesen(&neu, domain) || bewiesen(roh, domain));
        }
    }

    /// Beliebige Änderungen an den Zeilen selbst: Was dann noch als bewiesen
    /// gilt, liest auch der Gegenleser.
    #[test]
    fn was_gilt_liest_auch_der_gegenleser(
        wahl in any::<prop::sample::Index>(),
        aenderungen in prop::collection::vec((0usize..1600, 0usize..12, baustein()), 1..4),
    ) {
        let (_, roh) = wahl.get(&PROBEN);
        let mut neu = roh.clone();
        for (ort, weg, text) in aenderungen {
            let ort = ort.min(neu.len());
            let bis = (ort + weg).min(neu.len());
            neu.splice(ort..bis, text.bytes());
        }
        for domain in domains(&neu) {
            if bewiesen(&neu, &domain) && !bekannte_luecke(&neu) {
                prop_assert!(gegenleser(&neu, WIR, &domain), "{} {}", domain, String::from_utf8_lossy(&neu));
            }
        }
    }

    /// Der Schreiber von Stalwart nachgebaut (mail-auth 0.17.1,
    /// `auth_results.rs`; Stalwart 1.2.4, `write_received`). Was HELO,
    /// Umschlag, Signatur und Reverse-DNS auch sagen: Bewiesen ist genau die
    /// Domain, die DMARC bestand.
    #[test]
    fn nur_das_urteil_von_dmarc_zaehlt(
        helo in gesagt(), umschlag in gesagt(), ptr in gesagt(), d in gesagt(), s in gesagt(), i in gesagt(),
        // Ohne CR, LF und NUL: So weit kommt ein Wert in SMTP und DNS nicht.
        von in prop::sample::select(vec!["evil.example", "bank.example", "bank.example.evil.example", "ba(nk.example"]),
        pass in any::<bool>(), mit_dkim in any::<bool>(),
    ) {
        let eine = |w: &str| w.replace(['\r', '\n', '\0'], "");
        let (helo, umschlag, ptr) = (eine(&helo), eine(&umschlag), eine(&ptr));
        let (h, u) = (sauber(&helo), sauber(&umschlag));
        let dkim = if mit_dkim {
            format!(";\r\n\tdkim=fail (verification failed) header.i={} header.s={} header.b=AAAAAAAA;\r\n\tdkim=pass header.d={} header.s={} header.b=AAAAAAAA",
                zitiert(&i), sauber(&s), sauber(&d), sauber(&s))
        } else { String::new() };
        let urteil = if pass { "pass" } else { "fail (policy not aligned)" };
        let roh = format!(
            "Delivered-To: us@example.org\r\nX-Spam-Status: No\r\nReceived: from {helo} ({ptr} [192.0.2.9])\r\n\tby {WIR} (Stalwart SMTP) with ESMTP id 4D18;\r\n\tMon, 21 Dec 2026 07:29:36 +0000\r\n\
             Authentication-Results: {WIR}{dkim};\r\n\tspf=none ({WIR}: no SPF records found for postmaster@{h}) smtp.helo={h};\r\n\tspf=pass ({WIR}: domain of {u} designates 192.0.2.9 as permitted sender) smtp.mailfrom={};\r\n\tiprev=pass policy.iprev=192.0.2.9;\r\n\tdmarc={urteil} header.from={} policy.dmarc=none\r\n\
             Received-SPF: pass\r\nReturn-Path: <x>\r\n\r\n", zitiert(&umschlag), sauber(von));
        for domain in [BANK, "evil.example"] {
            if bewiesen(roh.as_bytes(), domain) {
                prop_assert!(pass && sauber(von) == domain, "{}", roh);
            }
        }
    }
}

/// Der Gegenleser ist nur etwas wert, wenn er selbst urteilt: Über alle Proben
/// sagen beide dasselbe, und beide Urteile kommen vor.
#[test]
fn beide_leser_urteilen_ueber_alle_proben_gleich() {
    let mut ja = 0;
    assert_eq!(PROBEN.len(), 210);
    for (name, roh) in PROBEN.iter() {
        for domain in [BANK, LADEN, "evil.example"] {
            let gilt = bewiesen(roh, domain);
            assert_eq!(gilt, gegenleser(roh, WIR, domain), "{name} {domain}");
            ja += usize::from(gilt);
        }
    }
    assert!(ja > 20, "{ja}");
}

/// Und er versteht, was RFC 8601 erlaubt und `prove_by` ablehnt.
#[test]
fn der_gegenleser_kennt_die_grammatik() {
    let kopf = |zeile: &str| {
        format!(
            "Received: from a (a (b\\)) [1]) by {WIR} (Stalwart SMTP) with ESMTP id 1; Mon\r\nAuthentication-Results: {zeile}\r\nReceived-SPF: x\r\n\r\n"
        )
    };
    for (zeile, gilt) in [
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
            gegenleser(kopf(zeile).as_bytes(), WIR, BANK),
            gilt,
            "{zeile}"
        );
    }
}
