//! The proof from the lines Stalwart writes.
//!
//! Stalwart writes `dmarc` as the last result, after values the sender
//! chooses, and the whole line **below** its own `Received`. `prove` in
//! `trust.rs` accepts neither, and that stays so: there are servers that copy
//! such values raw. Here only the form counts that Stalwart 1.2.4 is shown to
//! write (measured on 21.12.2026, `samples/`):
//!
//! - HELO, domains and selectors contain none of `( ) ; = " \`, spaces or
//!   control characters. MAIL FROM and `header.i` are otherwise quoted, with
//!   `\` before `"` and `\`.
//! - Over port 25 exactly these stand on top: `Delivered-To`, `X-Spam-Status`,
//!   `Received`, `Authentication-Results`, `Received-SPF`.
//!
//! Every deviation means: no proof. Reading goes character by character
//! following RFC 8601, section 2.2, never by searching for substrings. Even the
//! lines are read by [`fields`] itself: `trust::Headers::of` skips what is not a
//! field and normalizes foreign characters.
//!
//! **No mail can show the server's preconditions** (all in nanohive-mail's
//! README under its option `--empfangsserver`). The most important ones:
//!
//! 1. The server writes `Authentication-Results` and `Received-SPF` on every
//!    port that accepts strangers (default: only port 25). Otherwise the
//!    sender's lines move into their place.
//! 2. **Every domain with accounts on the server signs with DKIM.** For
//!    authenticated senders (465, 587, JMAP) Stalwart by default writes
//!    neither `Received` nor results; whoever has an account can bring both
//!    along. Only the `DKIM-Signature` the server puts above gives it away. The
//!    sender cannot prevent it: whether it is missing depends only on the
//!    domain and its key (`samples-dkim/`).
//!
//! **The remaining risk:** if a domain has no active key (never created,
//! deleted, disabled), each of its accounts can pose as any sender, and no mail
//! shows it. Whoever creates a domain or rotates keys must check this. If the
//! server wrote its `Received` for authenticated senders too
//! (`addReceivedHeader`), the risk would go away (`samples-authenticated/`); it
//! is not configured that way.

use crate::{Headers, trust};

/// What Stalwart puts above its own `Received` on delivery. If something else
/// stands there, the mail did not come in over port 25: `Return-Path` and
/// `DKIM-Signature` belong to authenticated senders.
const ABOVE_RECEIVED: [&str; 3] = ["delivered-to", "x-original-to", "x-spam-status"];

/// A server whose `Authentication-Results` have been measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    Stalwart,
}

impl Writer {
    /// The writer with this name, as a setting names it.
    pub fn from_name(name: &str) -> Option<Self> {
        (name == "stalwart").then_some(Self::Stalwart)
    }
}

/// Name in lower case and value on one line, the topmost field first.
pub(crate) type Fields = Vec<(String, String)>;

/// The fields from the top down to the first `Received-SPF`; below it, the
/// sender writes. `None` as soon as something up to there does not follow RFC
/// 5322, section 2.2: bytes that are not UTF-8, a line that is neither field
/// nor continuation, or a field name not made of visible ASCII. Whitespace is
/// only space and tab, everything else belongs to the value.
pub(crate) fn fields(raw: &[u8]) -> Option<Fields> {
    const WHITESPACE: [char; 2] = [' ', '\t'];
    let mut fields = Fields::new();
    for line in raw.split(|byte| *byte == b'\n') {
        let line = std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).ok()?;
        if line.is_empty() {
            break;
        }
        if line.starts_with(WHITESPACE) {
            let (_, value) = fields.last_mut()?;
            value.push(' ');
            value.push_str(line.trim_matches(WHITESPACE));
            continue;
        }
        let (name, value) = line.split_once(':')?;
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_graphic()) {
            return None;
        }
        let name = name.to_ascii_lowercase();
        let last = name == "received-spf";
        fields.push((name, value.trim_matches(WHITESPACE).to_owned()));
        if last {
            break;
        }
    }
    Some(fields)
}

impl Headers {
    /// Like [`prove`](trust::Headers::prove), for an explicitly named writer:
    /// whether `receiver` proved by DMARC that the mail comes from `domain`.
    /// The preconditions are at the top of `stalwart.rs`.
    pub fn prove_by(&self, writer: Writer, receiver: &str, domain: &str) -> bool {
        match writer {
            Writer::Stalwart => self.proven_by_stalwart(receiver, domain).is_some(),
        }
    }

    fn proven_by_stalwart(&self, receiver: &str, domain: &str) -> Option<()> {
        let mut fields = self
            .strict
            .as_ref()?
            .iter()
            .skip_while(|(name, _)| ABOVE_RECEIVED.contains(&name.as_str()));
        // Directly one below the other: further down, the sender writes.
        let mut next = |wanted: &str| {
            let (name, value) = fields.next()?;
            (name == wanted).then_some(value.as_str())
        };
        accepted(next("received")?, receiver)?;
        let results = next("authentication-results")?;
        // After it the server must write again. Otherwise a continuation line
        // at the start of the mail would hang on the results.
        next("received-spf")?;
        let proven = Reader(results).domain_with_pass(receiver)?;
        (!domain.is_empty() && proven.eq_ignore_ascii_case(domain)).then_some(())
    }
}

/// Whether Stalwart, under the name `receiver`, accepted the mail from a
/// foreign server. Only `ESMTP` and `ESMTPS` count. An `A` at the end
/// (`ESMTPA`, `ESMTPSA`, after RFC 6531 also `UTF8SMTPA`, `UTF8SMTPSA`) means
/// someone was logged in: then everything below comes from that sender.
fn accepted(received: &str, receiver: &str) -> Option<()> {
    // The name after `from` stands there raw. `Hop::of` in `trust.rs` only lets
    // lines with a single `by` through, so this is the server's.
    if !trust::names_exactly_one_server(received) {
        return None;
    }
    let (_, server) = received.rsplit_once(" by ")?;
    let rest = server
        .strip_prefix(receiver)?
        .strip_prefix(" (Stalwart SMTP) with ESMTP")?;
    let id = rest
        .strip_prefix('S')
        .unwrap_or(rest)
        .strip_prefix(" id ")?;
    let (id, _) = id.split_once("; ")?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())
}

/// One result: method, result value, whether a comment follows, properties.
struct AuthResult<'a> {
    method: &'a str,
    result: &'a str,
    has_comment: bool,
    properties: Vec<(&'a str, &'a str)>,
}

impl AuthResult<'_> {
    /// Whether it is `method` and names exactly these properties.
    fn is(&self, method: &str, names: &[&str]) -> bool {
        self.method == method
            && self
                .properties
                .iter()
                .map(|(name, _)| *name)
                .eq(names.iter().copied())
    }
}

/// The unread rest of a line.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    /// The domain for which DMARC passed, if the line has Stalwart's form from
    /// start to end: `dkim` any number of times, `spf` for HELO, `spf` for
    /// MAIL FROM, `iprev`, `dmarc`.
    fn domain_with_pass(mut self, receiver: &str) -> Option<&'a str> {
        self.take(receiver)?;
        let mut results = Vec::new();
        while !self.0.is_empty() {
            self.take("; ")?;
            results.push(self.result()?);
        }
        let [dkim @ .., helo, mailfrom, iprev, dmarc] = results.as_slice() else {
            return None;
        };
        let dkim_fits = dkim.iter().all(|e| {
            // Without properties if the signature could not be read.
            e.is("dkim", &[])
                || e.is("dkim", &["header.d", "header.s", "header.b"])
                || e.is("dkim", &["header.i", "header.s", "header.b"])
        });
        let fits = dkim_fits
            && helo.is("spf", &["smtp.helo"])
            && mailfrom.is("spf", &["smtp.mailfrom"])
            && iprev.is("iprev", &["policy.iprev"])
            && dmarc.is("dmarc", &["header.from", "policy.dmarc"])
            && dmarc.result == "pass"
            && !dmarc.has_comment;
        fits.then(|| dmarc.properties[0].1)
    }

    fn result(&mut self) -> Option<AuthResult<'a>> {
        let method = self.name()?;
        self.take("=")?;
        let result = self.name()?;
        let has_comment = self.0.starts_with(" (");
        if has_comment {
            self.take(" (")?;
            self.comment()?;
        }
        let mut properties = Vec::new();
        while self.take(" ").is_some() {
            let name = self.name()?;
            self.take("=")?;
            // Stalwart never quotes this value. Read with escapes, it would
            // not be the domain that stands there.
            if name == "header.from" && self.0.starts_with('"') {
                return None;
            }
            properties.push((name, self.value()?));
        }
        Some(AuthResult {
            method,
            result,
            has_comment,
            properties,
        })
    }

    fn take(&mut self, expected: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(expected)?;
        Some(())
    }

    /// The next characters, as long as `holds`.
    fn take_while(&mut self, holds: impl Fn(char) -> bool) -> &'a str {
        let end = self.0.find(|c| !holds(c)).unwrap_or(self.0.len());
        let (read, rest) = self.0.split_at(end);
        self.0 = rest;
        read
    }

    fn name(&mut self) -> Option<&'a str> {
        let name = self.take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.');
        (!name.is_empty()).then_some(name)
    }

    /// After the opening parenthesis. Stalwart does not nest and escapes
    /// nothing for these methods.
    fn comment(&mut self) -> Option<()> {
        self.take_while(|c| !"()\\\";=".contains(c) && !c.is_control());
        self.take(")")
    }

    fn value(&mut self) -> Option<&'a str> {
        if self.take("\"").is_none() {
            // Only the space separates. Stalwart leaves other Unicode spaces
            // in place; they belong to the value.
            let value = self.take_while(|c| !" ()\\\";=".contains(c) && !c.is_control());
            return (!value.is_empty()).then_some(value);
        }
        let start = self.0;
        loop {
            self.take_while(|c| c != '"' && c != '\\' && !c.is_control());
            if self.take("\"").is_some() {
                return Some(&start[..start.len() - self.0.len() - 1]);
            }
            self.take("\\")?;
            if self.take("\"").is_none() {
                self.take("\\")?;
            }
        }
    }
}

#[cfg(test)]
mod tests;
