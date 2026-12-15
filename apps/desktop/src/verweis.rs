//! Die Rückfrage vor dem Öffnen eines Verweises (Idee #735).
//!
//! Sie liegt als Schicht über dem Lesebereich, nicht oben im Gespräch: In
//! einem weit gescrollten Newsletter läge sie dort ausserhalb des Bildes, und
//! der Klick schiene nichts zu tun.
//!
//! Gezeigt wird das echte Ziel, der Rechner hervorgehoben und in ASCII
//! (`xn--…` statt kyrillischer Buchstaben, die wie lateinische aussehen).
//! Gewarnt wird, wenn der sichtbare Text eine andere Domain nennt als die, zu
//! der der Verweis führt („www.sparkasse.de“, der nach
//! `sparkasse.de.example.com` geht), und wenn vor dem Rechner eine Domain
//! als Benutzername steht (`https://sparkasse.de@example.com/`).
//!
//! Verglichen wird die **registrierbare Domain** (eTLD+1): `login.bank.de`
//! und `www.bank.de` sind dieselbe, `bank.de.example.com` und `bamk.de` sind
//! es nicht. Ohne die Public Suffix List: Die zweistufigen Endungen stehen
//! als kurze Liste unten. Fehlt dort eine, vergleicht die Prüfung bei Adressen
//! unter genau dieser Endung zu grob — das Ziel steht trotzdem immer
//! vollständig da.

use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::{Postfach, Symbol};

/// Ein angeklickter Verweis, der auf Bestätigung wartet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rueckfrage {
    /// Das Ziel, wie es in der Mail steht — das wird geöffnet.
    pub ziel: String,
    /// Das Ziel zum Anzeigen: der Rechner in ASCII.
    pub anzeige: String,
    /// Wo in `anzeige` der Rechner steht.
    pub rechner_stelle: Option<Range<usize>>,
    pub warnungen: Vec<Warnung>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Warnung {
    /// Der Linktext nennt eine Domain, das Ziel liegt woanders.
    FremdeDomain { genannt: String, ziel: String },
    /// Vor dem Rechner steht etwas mit `@` — ein Browser öffnet den Teil
    /// dahinter. Mit einer Domain darin ist das fast immer eine Täuschung.
    Benutzerteil { benutzer: String, ziel: String },
    /// Der Rechner enthält Zeichen ausserhalb von ASCII.
    Idn { rechner: String },
}

impl Warnung {
    fn text(&self) -> String {
        match self {
            Warnung::FremdeDomain { genannt, ziel } => {
                format!("Der Text des Verweises nennt „{genannt}“, er führt aber zu „{ziel}“.")
            }
            Warnung::Benutzerteil { benutzer, ziel } => format!(
                "Vor dem Ziel steht „{benutzer}@“ — das ist nur ein Benutzername. Der Verweis führt zu „{ziel}“."
            ),
            Warnung::Idn { rechner } => format!(
                "Der Rechnername enthält Sonderzeichen; in ASCII heisst er „{rechner}“. Buchstaben aus anderen Schriften können wie lateinische aussehen."
            ),
        }
    }
}

impl Rueckfrage {
    pub(crate) fn neu(ziel: String, linktext: Option<&str>) -> Self {
        let Some(teile) = zerlegen(&ziel) else {
            return Self {
                anzeige: ziel.clone(),
                ziel,
                rechner_stelle: None,
                warnungen: Vec::new(),
            };
        };
        let mut warnungen = Vec::new();
        let ziel_domain = registrierbar(&teile.rechner);
        if let Some(genannt) = linktext.and_then(domain_im_text)
            && registrierbar(&genannt) != ziel_domain
        {
            warnungen.push(Warnung::FremdeDomain {
                genannt,
                ziel: teile.rechner.clone(),
            });
        }
        if let Some(benutzer) = &teile.benutzer
            && domain_im_text(benutzer).is_some()
        {
            warnungen.push(Warnung::Benutzerteil {
                benutzer: benutzer.clone(),
                ziel: teile.rechner.clone(),
            });
        }
        if teile.idn {
            warnungen.push(Warnung::Idn {
                rechner: teile.rechner.clone(),
            });
        }
        let vorne = format!(
            "{}{}",
            teile.schema,
            teile
                .benutzer
                .as_ref()
                .map(|benutzer| format!("{benutzer}@"))
                .unwrap_or_default()
        );
        let anzeige = format!("{vorne}{}{}", teile.rechner, teile.rest);
        Self {
            ziel,
            rechner_stelle: Some(vorne.len()..vorne.len() + teile.rechner.len()),
            anzeige,
            warnungen,
        }
    }
}

/// Eine `http(s)`-Adresse in ihren Teilen.
#[derive(Debug, PartialEq, Eq)]
struct Adressteile {
    /// `https://`
    schema: String,
    benutzer: Option<String>,
    /// Klein, in ASCII (Punycode für Sonderzeichen).
    rechner: String,
    /// Port, Pfad, Abfrage, Anker — wie sie dastehen.
    rest: String,
    /// Der Rechner stand nicht in ASCII da.
    idn: bool,
}

fn zerlegen(adresse: &str) -> Option<Adressteile> {
    let adresse = adresse.trim();
    let (schema, rest) = adresse.split_once("://")?;
    if !schema.eq_ignore_ascii_case("http") && !schema.eq_ignore_ascii_case("https") {
        return None;
    }
    let ende = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let (autoritaet, hinten) = rest.split_at(ende);
    let (benutzer, rechner_port) = match autoritaet.rsplit_once('@') {
        Some((benutzer, rechner)) => (Some(benutzer.to_owned()), rechner),
        None => (None, autoritaet),
    };
    let (rechner, port) = if rechner_port.starts_with('[') {
        // IPv6: bis zur schliessenden Klammer.
        let schluss = rechner_port
            .find(']')
            .map_or(rechner_port.len(), |stelle| stelle + 1);
        rechner_port.split_at(schluss)
    } else {
        let doppelpunkt = rechner_port.find(':').unwrap_or(rechner_port.len());
        rechner_port.split_at(doppelpunkt)
    };
    let rechner = rechner.trim_end_matches('.');
    if rechner.is_empty() {
        return None;
    }
    let idn = !rechner.is_ascii();
    Some(Adressteile {
        schema: format!("{schema}://"),
        benutzer,
        rechner: als_ascii(rechner),
        rest: format!("{port}{hinten}"),
        idn,
    })
}

/// Ein Rechnername klein und in ASCII: jede Marke mit Sonderzeichen als
/// `xn--` + Punycode (RFC 3492). Die volle IDNA-Abbildung (NFC, Faltung)
/// fehlt — für Anzeige und Vergleich reicht Kleinschreibung.
fn als_ascii(rechner: &str) -> String {
    rechner
        .split(['.', '。', '．', '｡'])
        .map(|marke| {
            let marke = marke.to_lowercase();
            if marke.is_ascii() {
                marke
            } else {
                punycode(&marke).map_or(marke, |kodiert| format!("xn--{kodiert}"))
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Punycode-Kodierung nach RFC 3492, Abschnitt 6.3.
fn punycode(eingabe: &str) -> Option<String> {
    const BASIS: u32 = 36;
    const T_MIN: u32 = 1;
    const T_MAX: u32 = 26;
    const SCHRAEG: u32 = 38;
    const DAEMPFUNG: u32 = 700;
    fn anpassen(mut delta: u32, punkte: u32, erstes: bool) -> u32 {
        delta /= if erstes { DAEMPFUNG } else { 2 };
        delta += delta / punkte;
        let mut k = 0;
        while delta > ((BASIS - T_MIN) * T_MAX) / 2 {
            delta /= BASIS - T_MIN;
            k += BASIS;
        }
        k + (BASIS - T_MIN + 1) * delta / (delta + SCHRAEG)
    }
    fn ziffer(wert: u32) -> char {
        char::from(if wert < 26 {
            b'a' + wert as u8
        } else {
            b'0' + (wert - 26) as u8
        })
    }
    let zeichen: Vec<u32> = eingabe.chars().map(u32::from).collect();
    let mut ausgabe: String = eingabe.chars().filter(char::is_ascii).collect();
    let grund = ausgabe.len() as u32;
    let mut h = grund;
    if grund > 0 {
        ausgabe.push('-');
    }
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    while (h as usize) < zeichen.len() {
        let m = *zeichen.iter().filter(|&&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        for &c in &zeichen {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASIS;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    ausgabe.push(ziffer(t + (q - t) % (BASIS - t)));
                    q = (q - t) / (BASIS - t);
                    k += BASIS;
                }
                ausgabe.push(ziffer(q));
                bias = anpassen(delta, h + 1, h == grund);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(ausgabe)
}

/// Zweistufige öffentliche Endungen, unter denen man selbst registriert
/// (`example.co.uk`). Bewusst kurz, ohne Public Suffix List.
const ZWEISTUFIG: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk", "com.au",
    "net.au", "org.au", "edu.au", "gov.au", "co.nz", "org.nz", "co.jp", "ne.jp", "or.jp", "ac.jp",
    "co.at", "or.at", "gv.at", "ac.at", "com.br", "com.tr", "com.cn", "com.mx", "co.za", "co.in",
    "com.sg", "com.hk", "co.kr", "com.ar", "com.pl", "co.il", "com.ua", "co.id", "com.my",
];

/// Die registrierbare Domain (eTLD+1) eines Rechners in ASCII:
/// `login.bank.de` → `bank.de`, `shop.example.co.uk` → `example.co.uk`.
/// Eine IP-Adresse ist sie selbst.
fn registrierbar(rechner: &str) -> String {
    let rechner = als_ascii(rechner.trim_end_matches('.'));
    let ist_ip = rechner.starts_with('[')
        || rechner
            .split('.')
            .all(|teil| !teil.is_empty() && teil.bytes().all(|b| b.is_ascii_digit()));
    if ist_ip {
        return rechner;
    }
    let marken: Vec<&str> = rechner.split('.').collect();
    let n = marken.len();
    let letzte_zwei = if n >= 2 {
        marken[n - 2..].join(".")
    } else {
        rechner.clone()
    };
    let tiefe = if ZWEISTUFIG.contains(&letzte_zwei.as_str()) {
        3
    } else {
        2
    };
    marken[n.saturating_sub(tiefe)..].join(".")
}

/// Endungen, die im Linktext eher eine Datei meinen als eine Domain.
const DATEIENDUNGEN: &[&str] = &[
    "pdf", "jpg", "jpeg", "png", "gif", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv",
    "html", "htm", "php", "ics", "vcf", "eml",
];

/// Die erste Domain, die ein Text nennt: als Adresse (`https://…`), als
/// Mailadresse (`info@bank.de`) oder nackt (`www.bank.de`, `bank.de`) — in
/// ASCII.
pub(crate) fn domain_im_text(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|wort| {
        let wort = wort.trim_matches(|zeichen: char| {
            !zeichen.is_alphanumeric() && !matches!(zeichen, '/' | ':' | '.' | '-' | '@' | '_')
        });
        let wort = wort.trim_end_matches(['.', ':', '/']);
        if wort.contains("://") {
            return zerlegen(wort).map(|teile| teile.rechner);
        }
        let rechner = wort.rsplit_once('@').map_or(wort, |(_, rechner)| rechner);
        let rechner = rechner
            .split(['/', '?', '#', ':'])
            .next()
            .unwrap_or_default();
        let (vorne, endung) = rechner.rsplit_once('.')?;
        let ist_domain = !vorne.is_empty()
            && endung.chars().count() >= 2
            && endung.chars().all(char::is_alphabetic)
            && !DATEIENDUNGEN.contains(&endung.to_lowercase().as_str())
            && rechner
                .chars()
                .all(|zeichen| zeichen.is_alphanumeric() || matches!(zeichen, '.' | '-'))
            && !rechner.split('.').any(str::is_empty);
        ist_domain.then(|| als_ascii(rechner))
    })
}

/// Die Schicht über dem Lesebereich. Ein Klick daneben oder Esc schliesst.
pub(crate) fn rueckfrage_zeichnen(frage: &Rueckfrage, cx: &mut Context<Postfach>) -> AnyElement {
    let theme = cx.theme();
    let ziel = frage.ziel.clone();
    let ziel_kopieren = frage.ziel.clone();
    let gewarnt = !frage.warnungen.is_empty();

    // Das Ziel mit hervorgehobenem Rechner.
    let mut zeile = div()
        .text_sm()
        .whitespace_normal()
        .text_color(theme.muted_foreground);
    let anzeige = SharedString::from(frage.anzeige.clone());
    zeile = match frage.rechner_stelle.clone() {
        Some(stelle) => zeile.child(StyledText::new(anzeige).with_highlights([(
            stelle,
            HighlightStyle {
                color: Some(theme.foreground),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
        )])),
        None => zeile.child(anzeige),
    };

    let warnungen = frage.warnungen.iter().map(|warnung| {
        h_flex()
            .gap_2()
            .p_2()
            .items_start()
            .rounded_md()
            .bg(theme.danger.opacity(0.12))
            .text_color(theme.danger)
            .text_sm()
            .child(Icon::new(Symbol::OctagonAlert).small())
            // `min_w_0`: Sonst misst GPUI das Flex-Kind an seinem längsten
            // Wort und lässt den Text rechts aus der Karte laufen.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(warnung.text()),
            )
    });

    let karte = v_flex()
        .id("verweis-rueckfrage")
        .occlude()
        .w(px(480.0))
        .max_w(relative(0.9))
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .shadow_lg()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .font_weight(FontWeight::SEMIBOLD)
                .child(Icon::new(Symbol::ExternalLink).small())
                .child("Verweis öffnen?"),
        )
        .child(div().text_sm().child("Dieser Verweis führt zu:"))
        .child(zeile.min_w_0())
        .children(warnungen)
        .child(
            h_flex()
                .gap_2()
                .justify_end()
                .child(
                    Button::new("verweis-abbrechen")
                        .ghost()
                        .small()
                        .label("Abbrechen")
                        .on_click(cx.listener(|dies, _, _window, cx| {
                            dies.verweis_frage = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("verweis-kopieren")
                        .outline()
                        .small()
                        .label("Adresse kopieren")
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(ziel_kopieren.clone()));
                            dies.verweis_frage = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("verweis-oeffnen")
                        .when(gewarnt, |knopf| knopf.danger())
                        .when(!gewarnt, |knopf| knopf.primary())
                        .small()
                        .label("Im Browser öffnen")
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            cx.open_url(&ziel);
                            dies.verweis_frage = None;
                            cx.notify();
                        })),
                ),
        );

    div()
        .id("verweis-schicht")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(black().opacity(0.35))
        .on_click(cx.listener(|dies, _, _window, cx| {
            dies.verweis_frage = None;
            cx.notify();
        }))
        .child(karte)
        .into_any_element()
}

/// Unten links das Ziel des Verweises unter dem Zeiger — wie in jedem
/// Browser und Mailprogramm, und aus demselben Grund wie die Rückfrage:
/// Man sieht vor dem Klick, wohin er führt (#734).
pub(crate) fn statuszeile(ziel: String, cx: &mut Context<Postfach>) -> AnyElement {
    let theme = cx.theme();
    // Auch hier der Rechner in ASCII.
    let ziel = Rueckfrage::neu(ziel, None).anzeige;
    div()
        .absolute()
        .bottom_2()
        .left_2()
        .max_w(relative(0.8))
        .px_2()
        .py_0p5()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .text_xs()
        .text_color(theme.muted_foreground)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(ziel)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::{Rueckfrage, Warnung, domain_im_text, punycode, registrierbar, zerlegen};

    fn rechner(adresse: &str) -> Option<String> {
        zerlegen(adresse).map(|teile| teile.rechner)
    }

    #[test]
    fn rechner_ohne_benutzer_und_port() {
        assert_eq!(rechner("https://Bank.de/login").as_deref(), Some("bank.de"));
        assert_eq!(rechner("http://bank.de:8080?x").as_deref(), Some("bank.de"));
        assert_eq!(
            rechner("https://bank.de@boese.example/x").as_deref(),
            Some("boese.example")
        );
        assert_eq!(rechner("https://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(rechner("mailto:a@b.de"), None);
        assert_eq!(rechner("javascript:alert(1)"), None);
    }

    #[test]
    fn punycode_nach_rfc_3492() {
        assert_eq!(punycode("bücher").as_deref(), Some("bcher-kva"));
        assert_eq!(punycode("münchen").as_deref(), Some("mnchen-3ya"));
        // „pаypal“ mit kyrillischem а (U+0430).
        assert_eq!(punycode("p\u{430}ypal").as_deref(), Some("pypal-4ve"));
        // Beispiel (A) aus RFC 3492, 7.1 (Arabisch).
        assert_eq!(
            punycode("\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}")
                .as_deref(),
            Some("egbpdaj6bu4bxfgehfvwxn")
        );
    }

    #[test]
    fn registrierbare_domain() {
        assert_eq!(registrierbar("login.bank.de"), "bank.de");
        assert_eq!(registrierbar("bank.de"), "bank.de");
        assert_eq!(registrierbar("sparkasse.de.evil.com"), "evil.com");
        assert_eq!(registrierbar("shop.example.co.uk"), "example.co.uk");
        assert_eq!(registrierbar("192.168.1.10"), "192.168.1.10");
        assert_eq!(registrierbar("localhost"), "localhost");
    }

    #[test]
    fn domain_im_text_findet_was_der_text_behauptet() {
        for (text, domain) in [
            ("www.Bank.de", Some("www.bank.de")),
            ("Hier: https://bank.de/konto ansehen", Some("bank.de")),
            ("Schreiben Sie an info@bank.de.", Some("bank.de")),
            ("(bank.de)", Some("bank.de")),
            ("Jetzt bestätigen", None),
            ("Rechnung.pdf", None),
            ("Version 2.5", None),
            ("Mehr erfahren …", None),
        ] {
            assert_eq!(domain_im_text(text).as_deref(), domain, "{text}");
        }
    }

    /// Die Verweis-Sicherheit: Wann gewarnt wird und wann nicht.
    #[test]
    fn verweis_sicherheit() {
        let frage = |ziel: &str, text: Option<&str>| Rueckfrage::neu(ziel.to_owned(), text);
        let fremd = |ziel: &str, text: &str| {
            frage(ziel, Some(text))
                .warnungen
                .iter()
                .any(|warnung| matches!(warnung, Warnung::FremdeDomain { .. }))
        };
        // Dieselbe registrierbare Domain: keine Warnung.
        assert!(!fremd("https://www.sparkasse.de/a", "sparkasse.de"));
        assert!(!fremd("https://login.sparkasse.de/a", "www.sparkasse.de"));
        assert!(!fremd("https://sparkasse.de/a", "Jetzt anmelden"));
        assert!(!fremd("https://shop.example.co.uk/", "www.example.co.uk"));
        // Die Domain im Text als Unterdomain einer fremden.
        assert!(fremd(
            "https://sparkasse.de.evil.com/login",
            "www.sparkasse.de"
        ));
        // Ein vertauschtes Zeichen.
        assert!(fremd("https://paypa1.com/", "paypal.com"));
        // Gleiches Ende ohne Domaingrenze.
        assert!(fremd("https://meinesparkasse.de/", "sparkasse.de"));
        // Fremde Endung unter einer zweistufigen.
        assert!(fremd("https://evil.co.uk/", "example.co.uk"));

        // Benutzerteil vor dem Rechner.
        let benutzer = frage("https://sparkasse.de@evil.com/", None);
        assert_eq!(
            benutzer.warnungen,
            [Warnung::Benutzerteil {
                benutzer: "sparkasse.de".to_owned(),
                ziel: "evil.com".to_owned()
            }]
        );
        assert!(fremd(
            "https://sparkasse.de@evil.com/",
            "https://sparkasse.de"
        ));

        // IDN: kyrillisches а in „paypal“. Angezeigt in ASCII, gewarnt.
        let idn = frage("https://p\u{430}ypal.com/konto", Some("paypal.com"));
        assert_eq!(idn.anzeige, "https://xn--pypal-4ve.com/konto");
        assert_eq!(
            &idn.anzeige[idn.rechner_stelle.clone().unwrap()],
            "xn--pypal-4ve.com"
        );
        assert!(idn.warnungen.contains(&Warnung::Idn {
            rechner: "xn--pypal-4ve.com".to_owned()
        }));
        assert!(fremd("https://p\u{430}ypal.com/konto", "paypal.com"));
        // Dieselbe Umlautdomain im Text und im Ziel: nur der IDN-Hinweis.
        let umlaut = frage("https://bücher.de/", Some("bücher.de"));
        assert_eq!(
            umlaut.warnungen,
            [Warnung::Idn {
                rechner: "xn--bcher-kva.de".to_owned()
            }]
        );

        // Ein harmloser Verweis: Anzeige wie Ziel, nichts zu warnen.
        let harmlos = frage("https://example.org/a?b=1#c", Some("Mehr lesen"));
        assert_eq!(harmlos.anzeige, "https://example.org/a?b=1#c");
        assert!(harmlos.warnungen.is_empty());
    }
}
