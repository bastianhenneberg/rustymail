//! Der Beweis aus den Zeilen von Stalwart.
//!
//! Stalwart schreibt `dmarc` als letztes Ergebnis, hinter Werte, die der
//! Absender wählt, und die ganze Zeile **unter** sein eigenes `Received`.
//! `prove` in `trust.rs` lässt beides nicht gelten, und das bleibt so: Es gibt
//! Server, die solche Werte roh abschreiben. Hier gilt nur die Form, die
//! Stalwart 1.2.4 nachweislich schreibt (gemessen am 21.12.2026, `proben/`):
//!
//! - In HELO, Domains und Selektoren fehlen `( ) ; = " \`, Leerzeichen und
//!   Steuerzeichen. MAIL FROM und `header.i` stehen sonst in
//!   Anführungszeichen, mit `\` vor `"` und `\`.
//! - Über Port 25 stehen oben genau: `Delivered-To`, `X-Spam-Status`,
//!   `Received`, `Authentication-Results`, `Received-SPF`.
//!
//! Jede Abweichung heißt: kein Beweis. Gelesen wird Zeichen für Zeichen nach
//! RFC 8601, Abschnitt 2.2, nie nach Teilstrings gesucht. Schon die Zeilen
//! liest [`felder`] selbst: `trust::Headers::of` übergeht, was kein Feld ist,
//! und gleicht fremde Zeichen an.
//!
//! **Voraussetzungen am Server kann keine Mail zeigen** (alle im README unter
//! `--empfangsserver`). Die wichtigsten:
//!
//! 1. Der Server schreibt `Authentication-Results` und `Received-SPF` auf jedem
//!    Port, der Fremde annimmt (Vorgabe: nur Port 25). Sonst rücken die Zeilen
//!    des Absenders an deren Stelle.
//! 2. **Jede Domain mit Konten auf dem Server signiert mit DKIM.** Bei
//!    angemeldeten Absendern (465, 587, JMAP) schreibt Stalwart in der Vorgabe
//!    weder `Received` noch Ergebnisse; wer ein Konto hat, kann beide selbst
//!    mitbringen. Nur die `DKIM-Signature`, die der Server darübersetzt,
//!    verrät es. Der Absender kann sie nicht verhindern: Ihr Fehlen hängt nur
//!    an der Domain und ihrem Schlüssel (`proben-dkim/`).
//!
//! **Das Restrisiko:** Hat eine Domain keinen aktiven Schlüssel (nie angelegt,
//! gelöscht, stillgelegt), kann jedes ihrer Konten sich als beliebiger Absender
//! ausgeben, und keine Mail zeigt das. Wer eine Domain anlegt oder Schlüssel
//! wechselt, muss es prüfen. Schriebe der Server sein `Received` auch bei
//! angemeldeten Absendern (`addReceivedHeader`), entfiele das Risiko
//! (`proben-angemeldet/`); so ist er nicht eingestellt.

use crate::{Headers, trust};

/// Was Stalwart bei der Zustellung über das eigene `Received` setzt. Steht
/// dort etwas anderes, kam die Mail nicht über Port 25 herein: `Return-Path`
/// und `DKIM-Signature` gehören zu angemeldeten Absendern.
const UEBER_RECEIVED: [&str; 3] = ["delivered-to", "x-original-to", "x-spam-status"];

/// Ein Server, dessen `Authentication-Results` gemessen sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schreiber {
    Stalwart,
}

impl Schreiber {
    /// Der Schreiber mit diesem Namen, wie ihn eine Einstellung nennt.
    pub fn aus_name(name: &str) -> Option<Self> {
        (name == "stalwart").then_some(Self::Stalwart)
    }
}

/// Name in Kleinbuchstaben und Wert auf einer Zeile, das oberste Feld zuerst.
pub(crate) type Felder = Vec<(String, String)>;

/// Die Felder von oben bis zum ersten `Received-SPF`; darunter schreibt der
/// Absender. `None`, sobald bis dahin etwas nicht nach RFC 5322, Abschnitt 2.2,
/// dasteht: Bytes, die kein UTF-8 sind, eine Zeile, die weder Feld noch
/// Fortsetzung ist, oder ein Feldname, der nicht aus sichtbarem ASCII besteht.
/// Leerraum sind nur Leerzeichen und Tab, alles andere gehört zum Wert.
pub(crate) fn felder(roh: &[u8]) -> Option<Felder> {
    const LEERRAUM: [char; 2] = [' ', '\t'];
    let mut felder = Felder::new();
    for zeile in roh.split(|byte| *byte == b'\n') {
        let zeile = std::str::from_utf8(zeile.strip_suffix(b"\r").unwrap_or(zeile)).ok()?;
        if zeile.is_empty() {
            break;
        }
        if zeile.starts_with(LEERRAUM) {
            let (_, wert) = felder.last_mut()?;
            wert.push(' ');
            wert.push_str(zeile.trim_matches(LEERRAUM));
            continue;
        }
        let (name, wert) = zeile.split_once(':')?;
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_graphic()) {
            return None;
        }
        let name = name.to_ascii_lowercase();
        let zuletzt = name == "received-spf";
        felder.push((name, wert.trim_matches(LEERRAUM).to_owned()));
        if zuletzt {
            break;
        }
    }
    Some(felder)
}

impl Headers {
    /// Wie [`prove`](trust::Headers::prove), für einen ausdrücklich genannten Schreiber:
    /// ob `receiver` per DMARC bewiesen hat, dass die Mail von `domain`
    /// kommt. Die Voraussetzungen stehen im Kopf von `stalwart.rs`.
    pub fn prove_by(&self, schreiber: Schreiber, receiver: &str, domain: &str) -> bool {
        match schreiber {
            Schreiber::Stalwart => self.von_stalwart(receiver, domain).is_some(),
        }
    }

    fn von_stalwart(&self, receiver: &str, domain: &str) -> Option<()> {
        let mut felder = self
            .streng
            .as_ref()?
            .iter()
            .skip_while(|(name, _)| UEBER_RECEIVED.contains(&name.as_str()));
        // Unmittelbar untereinander: Weiter unten schreibt der Absender.
        let mut naechstes = |gesucht: &str| {
            let (name, wert) = felder.next()?;
            (name == gesucht).then_some(wert.as_str())
        };
        angenommen(naechstes("received")?, receiver)?;
        let ergebnisse = naechstes("authentication-results")?;
        // Danach muss wieder der Server schreiben. Eine Fortsetzungszeile am
        // Anfang der Mail hinge sonst an den Ergebnissen.
        naechstes("received-spf")?;
        let bewiesen = Leser(ergebnisse).domain_mit_pass(receiver)?;
        (!domain.is_empty() && bewiesen.eq_ignore_ascii_case(domain)).then_some(())
    }
}

/// Ob Stalwart unter dem Namen `receiver` die Mail von einem fremden Server
/// annahm. Es gelten nur `ESMTP` und `ESMTPS`. Ein `A` am Ende (`ESMTPA`,
/// `ESMTPSA`, nach RFC 6531 auch `UTF8SMTPA`, `UTF8SMTPSA`) heißt, dass jemand
/// angemeldet war: Dann stammt alles darunter von diesem Absender.
fn angenommen(received: &str, receiver: &str) -> Option<()> {
    // Der Name nach `from` steht roh da. `Hop::of` in `trust.rs` lässt nur Zeilen mit einem
    // einzigen `by` durch, also ist es das des Servers.
    if !trust::nennt_genau_einen_server(received) {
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

/// Ein Ergebnis: Verfahren, Urteil, ob ein Kommentar folgt, Eigenschaften.
struct Ergebnis<'a> {
    verfahren: &'a str,
    urteil: &'a str,
    kommentar: bool,
    werte: Vec<(&'a str, &'a str)>,
}

impl Ergebnis<'_> {
    /// Ob es `verfahren` ist und genau diese Eigenschaften nennt.
    fn ist(&self, verfahren: &str, namen: &[&str]) -> bool {
        self.verfahren == verfahren
            && self
                .werte
                .iter()
                .map(|(name, _)| *name)
                .eq(namen.iter().copied())
    }
}

/// Der ungelesene Rest einer Zeile.
struct Leser<'a>(&'a str);

impl<'a> Leser<'a> {
    /// Die Domain, für die DMARC bestand, wenn die Zeile von vorn bis hinten
    /// die Form von Stalwart hat: `dkim` beliebig oft, `spf` für HELO, `spf`
    /// für MAIL FROM, `iprev`, `dmarc`.
    fn domain_mit_pass(mut self, receiver: &str) -> Option<&'a str> {
        self.nimm(receiver)?;
        let mut ergebnisse = Vec::new();
        while !self.0.is_empty() {
            self.nimm("; ")?;
            ergebnisse.push(self.ergebnis()?);
        }
        let [dkim @ .., helo, mailfrom, iprev, dmarc] = ergebnisse.as_slice() else {
            return None;
        };
        let dkim_passt = dkim.iter().all(|e| {
            // Ohne Werte, wenn die Signatur nicht zu lesen war.
            e.ist("dkim", &[])
                || e.ist("dkim", &["header.d", "header.s", "header.b"])
                || e.ist("dkim", &["header.i", "header.s", "header.b"])
        });
        let passt = dkim_passt
            && helo.ist("spf", &["smtp.helo"])
            && mailfrom.ist("spf", &["smtp.mailfrom"])
            && iprev.ist("iprev", &["policy.iprev"])
            && dmarc.ist("dmarc", &["header.from", "policy.dmarc"])
            && dmarc.urteil == "pass"
            && !dmarc.kommentar;
        passt.then(|| dmarc.werte[0].1)
    }

    fn ergebnis(&mut self) -> Option<Ergebnis<'a>> {
        let verfahren = self.name()?;
        self.nimm("=")?;
        let urteil = self.name()?;
        let kommentar = self.0.starts_with(" (");
        if kommentar {
            self.nimm(" (")?;
            self.kommentar()?;
        }
        let mut werte = Vec::new();
        while self.nimm(" ").is_some() {
            let name = self.name()?;
            self.nimm("=")?;
            // Diesen Wert zitiert Stalwart nie. Mit Escapes gelesen, wäre er
            // nicht die Domain, die dasteht.
            if name == "header.from" && self.0.starts_with('"') {
                return None;
            }
            werte.push((name, self.wert()?));
        }
        Some(Ergebnis {
            verfahren,
            urteil,
            kommentar,
            werte,
        })
    }

    fn nimm(&mut self, erwartet: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(erwartet)?;
        Some(())
    }

    /// Die nächsten Zeichen, solange `gilt`.
    fn solange(&mut self, gilt: impl Fn(char) -> bool) -> &'a str {
        let ende = self.0.find(|z| !gilt(z)).unwrap_or(self.0.len());
        let (gelesen, rest) = self.0.split_at(ende);
        self.0 = rest;
        gelesen
    }

    fn name(&mut self) -> Option<&'a str> {
        let name = self.solange(|z| z.is_ascii_lowercase() || z.is_ascii_digit() || z == '.');
        (!name.is_empty()).then_some(name)
    }

    /// Hinter der öffnenden Klammer. Stalwart schachtelt nicht und maskiert
    /// bei diesen Verfahren nichts.
    fn kommentar(&mut self) -> Option<()> {
        self.solange(|z| !"()\\\";=".contains(z) && !z.is_control());
        self.nimm(")")
    }

    fn wert(&mut self) -> Option<&'a str> {
        if self.nimm("\"").is_none() {
            // Nur das Leerzeichen trennt. Andere Leerzeichen aus Unicode lässt
            // Stalwart stehen, sie gehören zum Wert.
            let wert = self.solange(|z| !" ()\\\";=".contains(z) && !z.is_control());
            return (!wert.is_empty()).then_some(wert);
        }
        let anfang = self.0;
        loop {
            self.solange(|z| z != '"' && z != '\\' && !z.is_control());
            if self.nimm("\"").is_some() {
                return Some(&anfang[..anfang.len() - self.0.len() - 1]);
            }
            self.nimm("\\")?;
            if self.nimm("\"").is_none() {
                self.nimm("\\")?;
            }
        }
    }
}

#[cfg(test)]
mod tests;
