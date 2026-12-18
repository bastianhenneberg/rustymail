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
    /// Klein, in ASCII (`xn--…` für Sonderzeichen).
    rechner: String,
    /// Port, Pfad, Abfrage, Anker — so, wie der Browser sie aufruft.
    rest: String,
    /// Der Rechner ist ein internationalisierter Name (`xn--`).
    idn: bool,
}

/// Zerlegt mit `url` (WHATWG-Regeln), nicht von Hand: An einer
/// Sicherheitsstelle muss die Prüfung denselben Rechner sehen, den der
/// Browser öffnet — auch bei `\` statt `/`, Tabs in der Adresse,
/// Prozentkodierung oder Zahlenformen von IP-Adressen. Den Rechner liefert
/// `url` schon klein und in ASCII (IDNA über `idna`).
fn zerlegen(adresse: &str) -> Option<Adressteile> {
    let url = url::Url::parse(adresse.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let rechner = url.host_str()?.trim_end_matches('.').to_owned();
    if rechner.is_empty() {
        return None;
    }
    let benutzer = match (url.username(), url.password()) {
        ("", None) => None,
        (name, None) => Some(name.to_owned()),
        (name, Some(kennwort)) => Some(format!("{name}:{kennwort}")),
    };
    let idn = rechner.split('.').any(|marke| marke.starts_with("xn--"));
    Some(Adressteile {
        schema: format!("{}://", url.scheme()),
        benutzer,
        rest: url[url::Position::AfterHost..].to_owned(),
        rechner,
        idn,
    })
}

/// Ein Rechnername klein und in ASCII (`bücher.de` → `xn--bcher-kva.de`),
/// nach UTS #46 über `idna` — wie im Browser. Was `idna` ablehnt, bleibt
/// klein geschrieben stehen.
fn als_ascii(rechner: &str) -> String {
    idna::domain_to_ascii(rechner).unwrap_or_else(|_| rechner.to_lowercase())
}

/// Zweistufige öffentliche Endungen, unter denen man selbst registriert
/// (`example.co.uk`). Bewusst kurz und bewusst **ohne Public Suffix List**:
/// Fehlt eine Endung, vergleicht die Prüfung darunter zu grob; das Ziel
/// steht in der Rückfrage trotzdem immer vollständig da.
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
    use super::{Rueckfrage, Warnung, als_ascii, domain_im_text, registrierbar, zerlegen};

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

    /// `idna` kodiert nach RFC 3492 — hier mitgeprüft, weil die Anzeige
    /// in der Rückfrage davon abhängt.
    #[test]
    fn punycode_nach_rfc_3492() {
        assert_eq!(als_ascii("bücher.de"), "xn--bcher-kva.de");
        assert_eq!(als_ascii("MÜNCHEN.de"), "xn--mnchen-3ya.de");
        // „pаypal“ mit kyrillischem а (U+0430).
        assert_eq!(als_ascii("p\u{430}ypal.com"), "xn--pypal-4ve.com");
        // Beispiel (A) aus RFC 3492, 7.1 (Arabisch).
        assert_eq!(
            als_ascii(
                "\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}"
            ),
            "xn--egbpdaj6bu4bxfgehfvwxn"
        );
    }

    /// Was ein Browser aus einer verbogenen Adresse macht, sieht auch die
    /// Prüfung.
    #[test]
    fn zerlegt_wie_der_browser() {
        // Rückwärtsstrich gilt bei http(s) als Schrägstrich.
        assert_eq!(
            rechner("https://evil.com\\@sparkasse.de/").as_deref(),
            Some("evil.com")
        );
        // Zahlenform einer IP-Adresse.
        assert_eq!(rechner("http://0x7f.1/").as_deref(), Some("127.0.0.1"));
        // Tab und Zeilenumbruch fallen weg.
        assert_eq!(rechner("https://bank\t.de/").as_deref(), Some("bank.de"));
        // Kennwort im Benutzerteil.
        let teile = zerlegen("https://a.de:geheim@evil.com/").unwrap();
        assert_eq!(teile.benutzer.as_deref(), Some("a.de:geheim"));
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

    /// Ab der Stelle `beginn` bis zum Ende des Ausdrucks: bis zum `;` oder
    /// `,` auf derselben Klammerebene oder bis zur Klammer, die den
    /// Ausdruck umschliesst (`.child(…html(…).…)`).
    fn ausdruck(quelle: &str, beginn: usize) -> &str {
        let mut tiefe = 0i32;
        let mut kommentar = false;
        let mut vorher = ' ';
        for (stelle, zeichen) in quelle[beginn..].char_indices() {
            // Zeilenkommentare zählen nicht: Ein Komma darin beendet nichts.
            if kommentar {
                kommentar = zeichen != '\n';
                vorher = ' ';
                continue;
            }
            if vorher == '/' && zeichen == '/' {
                kommentar = true;
                continue;
            }
            vorher = zeichen;
            match zeichen {
                '(' | '[' | '{' => tiefe += 1,
                ')' | ']' | '}' => {
                    tiefe -= 1;
                    if tiefe < 0 {
                        return &quelle[beginn..beginn + stelle];
                    }
                }
                ';' | ',' if tiefe == 0 => return &quelle[beginn..beginn + stelle],
                _ => {}
            }
        }
        &quelle[beginn..]
    }

    fn quellen(ordner: &std::path::Path, dateien: &mut Vec<std::path::PathBuf>) {
        for eintrag in std::fs::read_dir(ordner).expect("Quellordner") {
            let pfad = eintrag.expect("Eintrag").path();
            if pfad.is_dir() {
                quellen(&pfad, dateien);
            } else if pfad.extension().is_some_and(|endung| endung == "rs") {
                dateien.push(pfad);
            }
        }
    }

    /// Bug #1899: Ein `TextView` (oder Rich-Text-Kontext) ohne
    /// `on_link_click` öffnet einen angeklickten Verweis selbst über
    /// `App::open_url` — ohne Rückfrage und mit jedem Schema (`file:`,
    /// `javascript:` …). So war es im übernommenen Zitat der Schreibmaske.
    /// Jede Stelle, die Mail-HTML oder -Text zeichnet, muss Klicks selbst
    /// behandeln: über die Rückfrage oder gar nicht.
    #[test]
    fn kein_verweis_oeffnet_sich_ohne_eigenen_klickweg() {
        // Zerlegt, damit dieser Test sich nicht selbst findet.
        let anfaenge = [
            concat!("TextView", "::"),
            concat!("RenderContext", "::"),
            concat!("HtmlElement", "::"),
            concat!("MarkdownElement", "::"),
        ];
        let riegel = concat!(".on_link", "_click(");
        let mut dateien = Vec::new();
        quellen(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut dateien,
        );
        let mut gefunden = 0;
        let mut offen = Vec::new();
        for datei in &dateien {
            let quelle = std::fs::read_to_string(datei).expect("Quelle lesbar");
            for anfang in anfaenge {
                for (beginn, _) in quelle.match_indices(anfang) {
                    gefunden += 1;
                    if !ausdruck(&quelle, beginn).contains(riegel) {
                        let zeile = quelle[..beginn].lines().count();
                        offen.push(format!("{}:{zeile}", datei.display()));
                    }
                }
            }
        }
        // Findet der Test nichts mehr, prüft er nichts mehr.
        assert!(gefunden >= 2, "nur {gefunden} Stellen gefunden");
        assert!(
            offen.is_empty(),
            "Verweise ohne eigenen Klickweg: {offen:?}"
        );
    }
}
