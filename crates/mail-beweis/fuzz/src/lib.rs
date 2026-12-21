//! Ein zweiter Leser derselben Kopfzeilen, unabhängig von `stalwart.rs` nach
//! RFC 5322 und RFC 8601 geschrieben. Er kennt verschachtelte Kommentare,
//! Zitate mit Escapes, freie Leerräume und beliebige Schreibung der Verfahren.
//! In der Form ist er also weiter als `prove_by`, in der Aussage gleich
//! streng. Deshalb gilt nur eine Richtung: Was `prove_by` beweist, muss auch
//! er lesen.

use mail_beweis::{Headers, Schreiber};

pub const WIR: &str = "mx.example.org";
pub const BANK: &str = "bank.example";
pub const LADEN: &str = "shop.example";

pub fn bewiesen(roh: &[u8], domain: &str) -> bool {
    Headers::of(roh).prove_by(Schreiber::Stalwart, WIR, domain)
}

#[derive(Debug, Clone, PartialEq)]
enum Marke {
    Wort(Vec<u8>),
    Zitat(Vec<u8>),
    Strich,
    Gleich,
    Leer,
}
use Marke::*;

/// Zerlegt einen Feldwert. `None` bei offenen Klammern oder Zitaten und, in
/// den Ergebnissen, bei Steuerzeichen. In `Received` stehen HELO und
/// Reverse-DNS roh; ein Steuerzeichen dort ändert nicht, was die Zeile sagt.
fn marken(wert: &[u8], ergebnisse: bool) -> Option<Vec<Marke>> {
    let mut aus = Vec::new();
    let mut i = 0;
    while i < wert.len() {
        match wert[i] {
            b' ' | b'\t' => {
                i += 1;
                aus.push(Leer);
            }
            b'(' => {
                let mut tiefe = 0;
                loop {
                    match *wert.get(i)? {
                        b'\\' => i += 1,
                        b'(' => tiefe += 1,
                        b')' => tiefe -= 1,
                        z if ergebnisse && z < 32 && z != b'\t' => return None,
                        _ => {}
                    }
                    i += 1;
                    if tiefe == 0 {
                        break;
                    }
                }
                aus.push(Leer);
            }
            b')' => return None,
            b'"' => {
                let mut inhalt = Vec::new();
                i += 1;
                loop {
                    match *wert.get(i)? {
                        b'"' => break,
                        b'\\' => {
                            i += 1;
                            inhalt.push(*wert.get(i)?);
                        }
                        z if z < 32 && z != b'\t' => return None,
                        z => inhalt.push(z),
                    }
                    i += 1;
                }
                i += 1;
                aus.push(Zitat(inhalt));
            }
            b';' => {
                i += 1;
                aus.push(Strich);
            }
            b'=' if ergebnisse => {
                i += 1;
                aus.push(Gleich);
            }
            _ => {
                let anfang = i;
                while i < wert.len()
                    && !b" \t();\"".contains(&wert[i])
                    && !(ergebnisse && wert[i] == b'=')
                {
                    if ergebnisse && (wert[i] < 32 || wert[i] == 127) {
                        return None;
                    }
                    i += 1;
                }
                aus.push(Wort(wert[anfang..i].to_vec()));
            }
        }
    }
    aus.dedup_by(|a, b| *a == Leer && *b == Leer);
    Some(aus)
}

/// Die Felder bis zum ersten `received-spf`, ungefaltet, sonst unverändert.
/// `None`, wenn bis dahin eine Zeile weder Feld noch Fortsetzung ist.
fn felder(roh: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut aus: Vec<(String, Vec<u8>)> = Vec::new();
    for zeile in roh.split(|b| *b == b'\n') {
        let zeile = zeile.strip_suffix(b"\r").unwrap_or(zeile);
        if zeile.is_empty() {
            break;
        }
        if zeile[0] == b' ' || zeile[0] == b'\t' {
            aus.last_mut()?.1.extend_from_slice(zeile);
            continue;
        }
        if aus.last().is_some_and(|(name, _)| name == "received-spf") {
            break;
        }
        let ende = zeile.iter().position(|b| *b == b':')?;
        let name = &zeile[..ende];
        if name.is_empty() || !name.iter().all(|b| (33..=126).contains(b)) {
            return None;
        }
        let name = String::from_utf8(name.to_ascii_lowercase()).ok()?;
        aus.push((name, zeile[ende + 1..].to_vec()));
    }
    Some(aus)
}

pub fn gegenleser(roh: &[u8], server: &str, domain: &str) -> bool {
    lies(roh, server, domain).is_some()
}

fn lies(roh: &[u8], server: &str, domain: &str) -> Option<()> {
    let felder = felder(roh)?;
    let ort = felder.iter().position(|(name, _)| name == "received")?;
    let oben = ["delivered-to", "x-original-to", "x-spam-status"];
    if !felder[..ort]
        .iter()
        .all(|(n, _)| oben.contains(&n.as_str()))
    {
        return None;
    }
    let [(_, received), (an, ergebnisse), (sn, _), ..] = &felder[ort..] else {
        return None;
    };
    if an != "authentication-results" || sn != "received-spf" {
        return None;
    }
    received_von(received, server)?;
    let bewiesen = dmarc_domain(ergebnisse, server)?;
    (!domain.is_empty() && bewiesen.eq_ignore_ascii_case(domain.as_bytes())).then_some(())
}

fn received_von(wert: &[u8], server: &str) -> Option<()> {
    // `Hop::of` trennt hier an jedem Leerraum aus Unicode, auch an einem
    // einzelnen CR. Server, Protokoll und Kennung vergleicht `angenommen`
    // danach zeichengenau, also zählt das hier nicht als Abweichung.
    let wert = String::from_utf8_lossy(wert).replace(char::is_whitespace, " ");
    let marken = marken(wert.as_bytes(), false)?;
    let ende = marken.iter().position(|m| *m == Strich)?;
    let worte: Vec<&[u8]> = marken[..ende]
        .iter()
        .filter(|m| **m != Leer)
        .map(|m| match m {
            Wort(w) => Some(w.as_slice()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    // Zwischen `from` und `by` steht, was der Absender sagt.
    let [from, _, .., by, wer, with, wie, id, _] = worte[..] else {
        return None;
    };
    (from.eq_ignore_ascii_case(b"from")
        && by.eq_ignore_ascii_case(b"by")
        && wer.eq_ignore_ascii_case(server.as_bytes())
        && with.eq_ignore_ascii_case(b"with")
        && [&b"ESMTP"[..], b"ESMTPS"].contains(&wie)
        && id.eq_ignore_ascii_case(b"id"))
    .then_some(())
}

/// Die Domain des einzigen `dmarc`-Ergebnisses, wenn es `pass` ist.
fn dmarc_domain(wert: &[u8], server: &str) -> Option<Vec<u8>> {
    let marken = marken(wert, true)?;
    let mut teile = marken.split(|m| *m == Strich);
    let kopf: Vec<_> = teile.next()?.iter().filter(|m| **m != Leer).collect();
    match kopf[..] {
        [Wort(w) | Zitat(w)] if w.eq_ignore_ascii_case(server.as_bytes()) => {}
        _ => return None,
    }
    let mut gefunden = None;
    for teil in teile {
        // `name = wert`, der Wert reicht bis zum nächsten Leerraum.
        let mut paare: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut rest = teil;
        loop {
            while let [Leer, r @ ..] = rest {
                rest = r;
            }
            let [Wort(name), r @ ..] = rest else {
                if rest.is_empty() {
                    break;
                }
                return None;
            };
            rest = r;
            if let [Leer, r @ ..] = rest {
                rest = r;
            }
            let [Gleich, r @ ..] = rest else { return None };
            rest = r;
            if let [Leer, r @ ..] = rest {
                rest = r;
            }
            let mut inhalt = Vec::new();
            let mut da = false;
            while let [Wort(w) | Zitat(w), r @ ..] = rest {
                inhalt.extend_from_slice(w);
                da = true;
                rest = r;
            }
            if !da {
                return None;
            }
            paare.push((name.to_ascii_lowercase(), inhalt));
        }
        let (verfahren, urteil) = paare.first()?;
        if verfahren.split(|b| *b == b'/').next()? != b"dmarc" {
            continue;
        }
        let mut von = paare[1..].iter().filter(|(n, _)| n == b"header.from");
        let (Some((_, domain)), None) = (von.next(), von.next()) else {
            return None;
        };
        if gefunden.is_some() || !urteil.eq_ignore_ascii_case(b"pass") {
            return None;
        }
        gefunden = Some(domain.clone());
    }
    gefunden
}

/// Ob die Eingabe eine der gemeldeten Lücken berührt
/// (`tests/pruefung_rot.rs`). Die Eigenschaften klammern sie aus, damit sie
/// Neues finden und nicht immer dasselbe.
pub fn bekannte_luecke(roh: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(roh) else {
        return true;
    };
    if text.contains("header.from=\"") {
        return true;
    }
    for (nr, zeile) in text.split('\n').enumerate() {
        let zeile = zeile.strip_suffix('\r').unwrap_or(zeile);
        if zeile.is_empty() {
            return false;
        }
        if zeile.trim() != zeile.trim_matches([' ', '\t']) {
            return true;
        }
        if zeile.starts_with([' ', '\t']) {
            if nr == 0 {
                return true;
            }
            continue;
        }
        let Some((name, wert)) = zeile.split_once(':') else {
            return true;
        };
        if name.is_empty()
            || !name.bytes().all(|b| (33..=126).contains(&b))
            || wert.trim() != wert.trim_matches([' ', '\t'])
        {
            return true;
        }
    }
    false
}

/// Domains, die eine Eingabe selbst ins Spiel bringt, und die festen beiden.
pub fn domains(roh: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(roh);
    let mut aus = vec![BANK.to_owned(), LADEN.to_owned()];
    for (ort, gesucht) in text.match_indices("header.from=").take(4) {
        let rest = &text[ort + gesucht.len()..];
        aus.extend(rest.split([' ', '\r', '\n', ';']).next().map(str::to_owned));
    }
    aus
}
