//! A second reader of the same header lines, written independently of
//! `stalwart.rs` following RFC 5322 and RFC 8601. It knows nested comments,
//! quoted strings with escapes, free whitespace and any case of the methods.
//! In form it is therefore more lenient than `prove_by`, in what it concludes
//! just as strict. So only one direction holds: what `prove_by` proves, it
//! must read too.

use mail_provenance::{Headers, Writer};

pub const US: &str = "mx.example.org";
pub const BANK: &str = "bank.example";
pub const SHOP: &str = "shop.example";

pub fn proven(raw: &[u8], domain: &str) -> bool {
    Headers::of(raw).prove_by(Writer::Stalwart, US, domain)
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(Vec<u8>),
    Quoted(Vec<u8>),
    Semicolon,
    Equals,
    Space,
}
use Token::*;

/// Splits a field value. `None` on open parentheses or quotes and, in the
/// results, on control characters. In `Received`, HELO and reverse DNS stand
/// raw; a control character there does not change what the line says.
fn tokens(value: &[u8], results: bool) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < value.len() {
        match value[i] {
            b' ' | b'\t' => {
                i += 1;
                out.push(Space);
            }
            b'(' => {
                let mut depth = 0;
                loop {
                    match *value.get(i)? {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        c if results && c < 32 && c != b'\t' => return None,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                out.push(Space);
            }
            b')' => return None,
            b'"' => {
                let mut content = Vec::new();
                i += 1;
                loop {
                    match *value.get(i)? {
                        b'"' => break,
                        b'\\' => {
                            i += 1;
                            content.push(*value.get(i)?);
                        }
                        c if c < 32 && c != b'\t' => return None,
                        c => content.push(c),
                    }
                    i += 1;
                }
                i += 1;
                out.push(Quoted(content));
            }
            b';' => {
                i += 1;
                out.push(Semicolon);
            }
            b'=' if results => {
                i += 1;
                out.push(Equals);
            }
            _ => {
                let start = i;
                while i < value.len()
                    && !b" \t();\"".contains(&value[i])
                    && !(results && value[i] == b'=')
                {
                    if results && (value[i] < 32 || value[i] == 127) {
                        return None;
                    }
                    i += 1;
                }
                out.push(Word(value[start..i].to_vec()));
            }
        }
    }
    out.dedup_by(|a, b| *a == Space && *b == Space);
    Some(out)
}

/// The fields up to the first `received-spf`, unfolded, otherwise unchanged.
/// `None` if up to there a line is neither field nor continuation.
fn fields(raw: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for line in raw.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            break;
        }
        if line[0] == b' ' || line[0] == b'\t' {
            out.last_mut()?.1.extend_from_slice(line);
            continue;
        }
        if out.last().is_some_and(|(name, _)| name == "received-spf") {
            break;
        }
        let end = line.iter().position(|b| *b == b':')?;
        let name = &line[..end];
        if name.is_empty() || !name.iter().all(|b| (33..=126).contains(b)) {
            return None;
        }
        let name = String::from_utf8(name.to_ascii_lowercase()).ok()?;
        out.push((name, line[end + 1..].to_vec()));
    }
    Some(out)
}

pub fn cross_reader(raw: &[u8], server: &str, domain: &str) -> bool {
    read(raw, server, domain).is_some()
}

fn read(raw: &[u8], server: &str, domain: &str) -> Option<()> {
    let fields = fields(raw)?;
    let at = fields.iter().position(|(name, _)| name == "received")?;
    let above = ["delivered-to", "x-original-to", "x-spam-status"];
    if !fields[..at]
        .iter()
        .all(|(n, _)| above.contains(&n.as_str()))
    {
        return None;
    }
    let [(_, received), (an, results), (sn, _), ..] = &fields[at..] else {
        return None;
    };
    if an != "authentication-results" || sn != "received-spf" {
        return None;
    }
    received_by(received, server)?;
    let proven = dmarc_domain(results, server)?;
    (!domain.is_empty() && proven.eq_ignore_ascii_case(domain.as_bytes())).then_some(())
}

fn received_by(value: &[u8], server: &str) -> Option<()> {
    // `Hop::of` splits here at every Unicode whitespace, even a single CR.
    // `accepted` then compares server, protocol and id character by character,
    // so this does not count as a deviation here.
    let value = String::from_utf8_lossy(value).replace(char::is_whitespace, " ");
    let tokens = tokens(value.as_bytes(), false)?;
    let end = tokens.iter().position(|t| *t == Semicolon)?;
    let words: Vec<&[u8]> = tokens[..end]
        .iter()
        .filter(|t| **t != Space)
        .map(|t| match t {
            Word(w) => Some(w.as_slice()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    // Between `from` and `by` stands what the sender says.
    let [from, _, .., by, who, with, how, id, _] = words[..] else {
        return None;
    };
    (from.eq_ignore_ascii_case(b"from")
        && by.eq_ignore_ascii_case(b"by")
        && who.eq_ignore_ascii_case(server.as_bytes())
        && with.eq_ignore_ascii_case(b"with")
        && [&b"ESMTP"[..], b"ESMTPS"].contains(&how)
        && id.eq_ignore_ascii_case(b"id"))
    .then_some(())
}

/// The domain of the only `dmarc` result, if it is `pass`.
fn dmarc_domain(value: &[u8], server: &str) -> Option<Vec<u8>> {
    let tokens = tokens(value, true)?;
    let mut parts = tokens.split(|t| *t == Semicolon);
    let head: Vec<_> = parts.next()?.iter().filter(|t| **t != Space).collect();
    match head[..] {
        [Word(w) | Quoted(w)] if w.eq_ignore_ascii_case(server.as_bytes()) => {}
        _ => return None,
    }
    let mut found = None;
    for part in parts {
        // `name = value`, the value reaches to the next whitespace.
        let mut pairs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut rest = part;
        loop {
            while let [Space, r @ ..] = rest {
                rest = r;
            }
            let [Word(name), r @ ..] = rest else {
                if rest.is_empty() {
                    break;
                }
                return None;
            };
            rest = r;
            if let [Space, r @ ..] = rest {
                rest = r;
            }
            let [Equals, r @ ..] = rest else { return None };
            rest = r;
            if let [Space, r @ ..] = rest {
                rest = r;
            }
            let mut content = Vec::new();
            let mut present = false;
            while let [Word(w) | Quoted(w), r @ ..] = rest {
                content.extend_from_slice(w);
                present = true;
                rest = r;
            }
            if !present {
                return None;
            }
            pairs.push((name.to_ascii_lowercase(), content));
        }
        let (method, result) = pairs.first()?;
        if method.split(|b| *b == b'/').next()? != b"dmarc" {
            continue;
        }
        let mut from = pairs[1..].iter().filter(|(n, _)| n == b"header.from");
        let (Some((_, domain)), None) = (from.next(), from.next()) else {
            return None;
        };
        if found.is_some() || !result.eq_ignore_ascii_case(b"pass") {
            return None;
        }
        found = Some(domain.clone());
    }
    found
}

/// Domains an input brings into play itself, plus the fixed two.
pub fn domains(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw);
    let mut out = vec![BANK.to_owned(), SHOP.to_owned()];
    for (at, needle) in text.match_indices("header.from=").take(4) {
        let rest = &text[at + needle.len()..];
        out.extend(rest.split([' ', '\r', '\n', ';']).next().map(str::to_owned));
    }
    out
}
