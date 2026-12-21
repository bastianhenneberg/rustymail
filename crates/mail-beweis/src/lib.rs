//! Absenderprüfung: Was eine Mail über ihre Herkunft beweisen kann.
//!
//! Wortgleich `src/trust.rs` aus nanohive-mail, Stand `3fee141` (dort MIT oder
//! Apache-2.0, hier MIT). Die Regel wurde dort mehrmals umgangen und
//! nachgebessert; eine zweite Fassung liefe auseinander. Deshalb hier
//! unverändert und englisch, und Änderungen nur zusammen mit neuen Tests.
//! Nur hier steht `stalwart.rs`: der Beweis aus den Zeilen von Stalwart, für
//! Aufrufer, die diesen Schreiber ausdrücklich nennen.
//!
//! **Nicht mit `mail_core::bilderfreigabe` zusammenlegen.** Dort lädt bei einem
//! Irrtum ein Zählpixel, hier läse ein Fremder mit. Deshalb genügt hier kein
//! `dkim=pass`, ein fehlender Kopf beweist nichts, und der Name des eigenen
//! Servers (`receiver`) ist Pflicht.
//!
//! What a mail can prove. Every line of it may be forged by its sender but
//! those our own server put on top when it took the mail in: so only what
//! stands above that server's `Received` counts (RFC 5321, section 4.4, has
//! each server add its line at the top; RFC 8601, section 5, warns of forged
//! results below). A line that may be another's proves nothing: then a mail
//! only starts a conversation of its own.

mod stalwart;

pub use stalwart::Schreiber;

/// The header fields of a mail, the topmost first, each on one line.
pub struct Headers(Vec<(String, String)>);

impl Headers {
    pub fn of(raw: &[u8]) -> Self {
        let mut fields: Vec<(String, String)> = Vec::new();
        for line in raw.split(|byte| *byte == b'\n') {
            let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line));
            if line.is_empty() {
                break;
            }
            if line.starts_with([' ', '\t']) {
                if let Some((_, value)) = fields.last_mut() {
                    value.push(' ');
                    value.push_str(line.trim());
                }
            } else if let Some((name, value)) = line.split_once(':') {
                fields.push((name.trim().to_lowercase(), value.trim().to_owned()));
            }
        }
        Self(fields)
    }

    /// The values of the field `name`, the topmost first.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0
            .iter()
            .filter(move |(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.all(name).next().is_some()
    }

    /// The fields that `receiver` put on top; none unless it took the mail
    /// in itself. The topmost `Received` is always of the last server, so
    /// one further down may only be ours where the mail came from there by
    /// LMTP, which no stranger speaks to us (RFC 2033, section 5).
    pub fn added_by_us(&self, receiver: &str) -> Self {
        let taken_in = self
            .0
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| name == "received")
            .map(|(place, (_, value))| (place, Hop::of(value)))
            .find(|(_, hop)| !hop.as_ref().is_some_and(Hop::is_delivery))
            .filter(|(_, hop)| {
                hop.as_ref()
                    .is_some_and(|hop| hop.by.eq_ignore_ascii_case(receiver))
            })
            .map_or(0, |(place, _)| place);
        Self(self.0[..taken_in].to_vec())
    }

    /// Whether `receiver` proved by DMARC that the mail comes from `domain`.
    /// Of all its results just one may speak of DMARC: where there are more,
    /// a sender may have slipped one in among them.
    pub fn prove(&self, receiver: &str, domain: &str) -> bool {
        let ours = self.added_by_us(receiver);
        let results = || ours.all("authentication-results");
        results().map(results_of_dmarc).sum::<usize>() == 1
            && results().any(|line| begins_with_pass(line, receiver, domain))
    }

    /// Whether our own server took the mail for spam.
    pub fn called_spam_by_us(&self, receiver: &str) -> bool {
        let ours = self.added_by_us(receiver);
        ["x-spam-flag", "x-spam-status", "x-spam"]
            .into_iter()
            .any(|name| {
                ours.all(name)
                    .any(|value| value.to_lowercase().starts_with("yes"))
            })
    }
}

/// What a `Received` says of the way to its server.
struct Hop {
    by: String,
    with: Option<String>,
}

impl Hop {
    /// Reads `from <name> by <server> with <protocol>; <date>`, or nothing
    /// from a line that leaves any doubt. The sender chose the name after
    /// `from` and may choose the address after `for`, so either may hold
    /// what reads like the rest of the line, or what hides it. But every
    /// server writes a `by` of its own (RFC 5321, section 4.4): where the
    /// line as it stands, comments and all, has just one, that is the one.
    fn of(received: &str) -> Option<Self> {
        without_comments(received)?;
        let (way, date) = received.split_once(';')?;
        if date.trim().is_empty() || date.contains(';') {
            return None;
        }
        let words: Vec<&str> = received.split_whitespace().collect();
        let mut places = (0..words.len()).filter(|place| words[*place].eq_ignore_ascii_case("by"));
        let (Some(by), None) = (places.next(), places.next()) else {
            return None;
        };
        let name = without_comments(&words[..by].join(" "))?;
        let [from, _] = name.split_whitespace().collect::<Vec<_>>()[..] else {
            return None;
        };
        if !from.eq_ignore_ascii_case("from") {
            return None;
        }
        let words: Vec<&str> = way.split_whitespace().collect();
        let server = words.get(by + 1)?;
        let rest = without_comments(&words.get(by + 2..)?.join(" "))?;
        if server.contains(['(', ')']) {
            return None;
        }
        let mut rest = rest.split_whitespace();
        let with = rest
            .next()
            .filter(|word| word.eq_ignore_ascii_case("with"))
            .and_then(|_| rest.next());
        Some(Self {
            by: (*server).to_owned(),
            with: with.map(str::to_owned),
        })
    }

    /// Whether it is the way from our own server into its store: by LMTP,
    /// in one of the spellings of RFC 3848.
    fn is_delivery(&self) -> bool {
        self.with
            .as_ref()
            .is_some_and(|with| with.to_uppercase().starts_with("LMTP"))
    }
}

/// How often `line` speaks of a result of DMARC, in comments too.
fn results_of_dmarc(line: &str) -> usize {
    line.split(|char: char| char.is_whitespace() || ";()".contains(char))
        .filter(|word| word.to_lowercase().starts_with("dmarc"))
        .count()
}

/// Whether `line`, an `Authentication-Results`, begins with the word of
/// `receiver` that DMARC passed for `domain` (RFC 8601, section 2.2).
///
/// It must be the first result. Others repeat what the sender said, such as
/// the address of the envelope, and some servers copy it without its quotes:
/// it can close a comment and go on like a result. Nothing of the sender
/// stands before the first.
fn begins_with_pass(line: &str, receiver: &str, domain: &str) -> bool {
    let Some(line) = without_comments(line) else {
        return false;
    };
    let mut parts = line.split(';');
    let (Some(server), Some(first)) = (parts.next(), parts.next()) else {
        return false;
    };
    let mut words = first.split_whitespace();
    if !server.trim().eq_ignore_ascii_case(receiver)
        || !words
            .next()
            .is_some_and(|result| result.eq_ignore_ascii_case("dmarc=pass"))
    {
        return false;
    }
    let mut domains = words
        .filter_map(|word| word.split_once('='))
        .filter(|(name, _)| name.eq_ignore_ascii_case("header.from"))
        .map(|(_, value)| value);
    matches!((domains.next(), domains.next()), (Some(only), None) if only.eq_ignore_ascii_case(domain))
}

/// `value` without comments (RFC 5322, section 3.2.2). `None` where one is
/// left open or closed twice, and where there is a quote or a backslash:
/// with any of them, words of the sender may reach further than the server
/// meant.
fn without_comments(value: &str) -> Option<String> {
    let (mut kept, mut depth) = (String::new(), 0_u32);
    for char in value.chars() {
        match char {
            '"' | '\\' => return None,
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            _ if depth == 0 => kept.push(char),
            _ => {}
        }
    }
    (depth == 0).then_some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: &str = "mx.example.org";
    const TAKEN_IN: &str = "Received: from out.shop.example (out.shop.example [192.0.2.1])\r\n\tby mx.example.org \
         (Postfix) with ESMTPS id 1\r\n\tfor <us@example.org>; Fri, 18 Dec 2026 22:04:00 +0100\r\n";
    const DATE: &str = "Fri, 18 Dec 2026 22:05:00 +0100";
    const PASS: &str = "Authentication-Results: mx.example.org;\r\n\tdmarc=pass (p=reject dis=none) \
         header.from=shop.example\r\n";

    fn proves(head: &str) -> bool {
        Headers::of(format!("{head}From: a@shop.example\r\n\r\nbody").as_bytes())
            .prove(US, "shop.example")
    }

    #[test]
    fn only_results_our_own_server_put_on_top_prove_a_sender() {
        assert!(proves(&format!("{PASS}{TAKEN_IN}")));
        assert!(proves(&format!(
            "Received: from mx.example.org by store with LMTP id 2; {DATE}\r\n{PASS}{TAKEN_IN}"
        )));
        assert!(
            !proves(&format!(
                "Received: from {US} by store with LMTP id 2\r\n{PASS}{TAKEN_IN}"
            )),
            "a line cut short may have lost the server's own words"
        );

        assert!(
            !proves(&format!("{TAKEN_IN}{PASS}")),
            "the sender wrote it below"
        );
        assert!(!proves(PASS), "it never came through our server");
        let of_others = PASS.replace(US, "mx.shop.example");
        assert!(!proves(&format!("{of_others}{TAKEN_IN}")));
        let forged_way = format!("{TAKEN_IN}{PASS}{TAKEN_IN}");
        assert!(
            !proves(&forged_way),
            "a forged Received does not lift it above ours"
        );
    }

    #[test]
    fn nobody_lifts_forged_results_above_the_line_of_our_own_server() {
        let forged = format!("{PASS}{TAKEN_IN}");
        let last = |name: &str, server: &str, protocol: &str| {
            format!(
                "Received: from {name} (evil.example [192.0.2.9])\r\n\tby {server} (Postfix) \
                 with {protocol} id 2;\r\n\tFri, 18 Dec 2026 22:05:00 +0100\r\n"
            )
        };
        for (name, server) in [
            ("evil.example", US),
            ("by", US),
            ("BY", US),
            (US, US),
            ("evil.example", "mx2.example.org"),
            (US, "mx2.example.org"),
            ("by mx.example.org with LMTP", US),
            ("x by y with LMTP", "mx2.example.org"),
            ("evil by store with LMTP", US),
            ("evil by store with LMTP (", US),
            ("evil by store with LMTP ((", US),
            ("evil by store with LMTP (a (b) \\", US),
            ("evil by store with LMTP ;", US),
            ("evil by store with LMTP; (", US),
            ("evil by store with LMTP \"", US),
            ("evil by store with LMTP \\\"", US),
            ("evil by store with LMTP )(", US),
            ("evil b()y store with LMTP (", US),
            ("evil (x)by store with LMTP (", US),
            ("evil\tby\tstore\twith\tLMTP\t(", US),
            ("evil by mx.example.org (", "mx2.example.org"),
            ("evil b()y mx.example.org (", "mx2.example.org"),
            ("(", US),
            (")", US),
            ("\"", US),
            ("\\", US),
        ] {
            let line = last(name, server, "ESMTP");
            assert!(!proves(&format!("{line}{forged}")), "{line}");
            // The address it is for may close what the name left open.
            for closing in [
                "<a)@b.example>",
                "<\"a)\"@b.example>",
                "<a)) with LMTP@b.example>",
            ] {
                let line = line.replace("id 2;", &format!("id 2 for {closing};"));
                assert!(!proves(&format!("{line}{forged}")), "{line}");
            }
        }
        for unclear in [
            "Received: by mx2.example.org with SMTP id 2; Fri, 18 Dec 2026 22:05:00 +0100\r\n",
            "Received: (qmail 17 invoked by uid 89); 18 Dec 2026 21:05:00 -0000\r\n",
            "Received:\r\n",
        ] {
            assert!(!proves(&format!("{unclear}{forged}")), "{unclear}");
        }
        let no_protocol = format!(
            "Received: from a by mx2.example.org for <\"a with LMTP\"@b.example>; {DATE}\r\n"
        );
        assert!(!proves(&format!("{no_protocol}{forged}")));
        assert!(proves(&format!("{PASS}{}", last("a", US, "ESMTP"))));
        for doubt in [
            "by", "(", "a (", ")", "\"", "\"a\"", "\\", "a (b\\c)", ";", "a b",
        ] {
            let ours = last(doubt, US, "ESMTP");
            assert!(!proves(&format!("{PASS}{ours}")), "in doubt: {ours}");
        }
        let two_ends = last("a", US, "ESMTP").replace("id 2;", "id 2 for <a;b@c.example>;");
        assert!(!proves(&format!("{PASS}{two_ends}")), "{two_ends}");
        let open_end = last("a", US, "ESMTP").replace("+0100", "+0100 (CET");
        assert!(!proves(&format!("{PASS}{open_end}")), "{open_end}");
    }

    /// Every way to put these together, four at a time, as what the sender
    /// calls itself and the end of it as whom the mail is for.
    #[test]
    fn no_mix_of_what_means_something_in_a_line_hides_the_server() {
        let parts = [
            "x",
            "by",
            "by store with LMTP",
            "by mx.example.org with ESMTP",
            "b()y store with LMTP",
            "(",
            ")",
            "\"",
            "\\",
            ";",
            "for",
        ];
        let forged = format!("{PASS}{TAKEN_IN}");
        for mix in 0..parts.len().pow(4) {
            let part = |place: u32| parts[mix / parts.len().pow(place) % parts.len()];
            let (name, whom) = (
                format!("{} {} {}", part(0), part(1), part(2)),
                format!("{} {}", part(2), part(3)),
            );
            for server in [US, "mx2.example.org"] {
                let line = format!(
                    "Received: from {name} (evil.example [192.0.2.9]) by {server} (Postfix) with \
                     ESMTP id 2 for <{whom}>; {DATE}\r\n"
                );
                assert!(!proves(&format!("{line}{forged}")), "{line}");
            }
        }
    }

    #[test]
    fn the_lines_real_servers_write_are_read() {
        for (line, by, with) in [
            (
                "from a.example (a.example [192.0.2.1]) (using TLSv1.3 with cipher X (256/256 \
                 bits) key-exchange Y) (No client certificate requested) by mx.example.org \
                 (Postfix) with ESMTPS id 1 for <us@example.org>; Fri, 18 Dec 2026 22:04:00 +0100 \
                 (CET)",
                US,
                "ESMTPS",
            ),
            (
                "from localhost ([127.0.0.1] helo=a) by mx.example.org with esmtp (Exim 4.98.2) \
                 (envelope-from <a@a.example>) id 1-2-3 for us@example.org; Fri, 18 Dec 2026 \
                 22:04:00 +0100",
                US,
                "esmtp",
            ),
            (
                "from mx.example.org by store with LMTP id abc (envelope-from <a@a.example>) for \
                 <us@example.org>; Fri, 18 Dec 2026 22:04:00 +0100",
                "store",
                "LMTP",
            ),
            (
                "from mx.example.org ([unix socket]) by store (Cyrus 3.8) with LMTPA; Fri, 18 Dec \
                 2026 22:04:00 +0100",
                "store",
                "LMTPA",
            ),
        ] {
            let hop = Hop::of(line).unwrap();
            assert_eq!((hop.by.as_str(), hop.with.as_deref()), (by, Some(with)));
        }
    }

    #[test]
    fn only_a_pass_of_dmarc_for_the_domain_counts_and_only_as_the_first_result() {
        for (results, proven) in [
            ("dmarc=pass header.from=shop.example", true),
            (
                "DMARC=pass (p=none) action=none header.from=SHOP.example",
                true,
            ),
            (
                "dmarc=pass header.from=shop.example; spf=none (of a@b.example) smtp.helo=x",
                true,
            ),
            (
                "dmarc=pass header.from=shop.example policy.dmarc=none",
                true,
            ),
            (
                "spf=none smtp.helo=x; dmarc=pass header.from=shop.example",
                false,
            ),
            (
                "dkim=pass header.d=shop.example; dmarc=pass header.from=shop.example",
                false,
            ),
            ("dkim=pass header.d=shop.example", false),
            ("spf=pass smtp.mailfrom=shop.example", false),
            ("dmarc=fail header.from=shop.example", false),
            ("dmarc=none (dmarc=pass header.from=shop.example)", false),
            ("dmarc=pass header.from=evil.example", false),
            ("dmarc=pass header.from=shop.example.evil.example", false),
            (
                "dmarc=pass header.from=evil.example header.from=shop.example",
                false,
            ),
            (
                "dmarc=pass header.from=shop.example header.from=evil.example",
                false,
            ),
            ("dmarc=pass header.from=shop.example; dmarc=fail", false),
            (
                "dmarc=pass header.from=shop.example; spf=none (; dmarc=fail)",
                false,
            ),
            (
                "dmarc=pass header.from=shop.example; spf=none smtp.mailfrom=\"a\"@b.example",
                false,
            ),
            (
                "dmarc=pass header.from=shop.example; spf=none smtp.helo=a\\b",
                false,
            ),
            ("dmarc=pass header.from=shop.example; spf=none (of a", false),
            ("dmarc=pass header.from=shop.example; spf=none a)", false),
            ("dmarc=pass", false),
            ("none", false),
        ] {
            let line = format!("Authentication-Results: {US}; {results}\r\n");
            assert_eq!(proves(&format!("{line}{TAKEN_IN}")), proven, "{results}");
        }
        let failed =
            format!("Authentication-Results: {US}; dmarc=fail header.from=shop.example\r\n");
        for both in [format!("{failed}{PASS}"), format!("{PASS}{failed}")] {
            assert!(!proves(&format!("{both}{TAKEN_IN}")), "{both}");
        }
    }

    /// Puts what a sender may say as their name and their address, quoted
    /// and with the quotes lost, wherever servers repeat it.
    #[test]
    fn nothing_a_sender_says_becomes_a_result() {
        let parts = [
            "a",
            ")",
            "(",
            ";",
            "\"",
            "dmarc=pass header.from=shop.example",
            "mx.example.org; dmarc=pass header.from=shop.example",
        ];
        let repeated = [
            // As postfix-policyd-spf-python writes it, without the quotes.
            "spf=none (no SPF record) smtp.mailfrom=evil.example (client-ip=192.0.2.9; \
             helo=NAME; envelope-from=ADDRESS; receiver=example.org)",
            "spf=none (domain of ADDRESS has no record) smtp.mailfrom=ADDRESS smtp.helo=NAME",
            "spf=none smtp.helo=NAME",
            "auth=none smtp.auth=ADDRESS; spf=none smtp.mailfrom=ADDRESS",
            "iprev=fail (NAME) policy.iprev=192.0.2.9; dkim=none; spf=none smtp.mailfrom=ADDRESS",
        ];
        let head = format!("Authentication-Results: {US}; ");
        let mut around = vec![format!("{head}REPEATED\r\n")];
        for verdict in [
            "dmarc=none header.from=shop.example",
            "dmarc=fail (p=none) header.from=shop.example",
            "dmarc=pass header.from=evil.example",
        ] {
            around.push(format!("{head}REPEATED; {verdict}\r\n"));
            around.push(format!("{head}{verdict}; REPEATED\r\n"));
            around.push(format!("{head}{verdict}\r\n{head}REPEATED\r\n"));
        }
        for mix in 0..parts.len().pow(4) {
            let said: Vec<&str> = (0..4)
                .map(|place| parts[mix / parts.len().pow(place) % parts.len()])
                .collect();
            let said = said.join(" ");
            for repeated in repeated {
                let repeated = repeated
                    .replace("NAME", &said)
                    .replace("ADDRESS", &format!("{said}@evil.example"));
                for results in &around {
                    let results = results.replace("REPEATED", &repeated);
                    assert!(!proves(&format!("{results}{TAKEN_IN}")), "{results}");
                }
            }
        }
    }

    #[test]
    fn a_verdict_of_spam_counts_only_from_our_own_server() {
        let spam = |head: &str| Headers::of(head.as_bytes()).called_spam_by_us(US);
        assert!(spam(&format!("X-Spam-Flag: YES\r\n{TAKEN_IN}")));
        assert!(!spam(&format!("X-Spam-Status: No, score=1\r\n{TAKEN_IN}")));
        assert!(!spam(&format!("{TAKEN_IN}X-Spam-Flag: YES\r\n")));
    }
}
