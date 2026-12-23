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

use crate::{Mailbox, Symbol};

/// Ein angeklickter Verweis, der auf Bestätigung wartet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prompt {
    /// Das Ziel, wie es in der Mail steht — das wird geöffnet.
    pub target: String,
    /// Das Ziel zum Anzeigen: der Rechner in ASCII.
    pub display: String,
    /// Wo in `display` der Rechner steht.
    pub host_position: Option<Range<usize>>,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Warning {
    /// Der Linktext nennt eine Domain, das Ziel liegt woanders.
    ForeignDomain { named: String, target: String },
    /// Vor dem Rechner steht etwas mit `@` — ein Browser öffnet den Teil
    /// dahinter. Mit einer Domain darin ist das fast immer eine Täuschung.
    LocalPart { username: String, target: String },
    /// Der Rechner enthält Zeichen ausserhalb von ASCII.
    Idn { host: String },
}

impl Warning {
    fn text(&self) -> String {
        match self {
            Warning::ForeignDomain { named, target } => {
                format!("Der Text des Verweises nennt „{named}“, er führt aber zu „{target}“.")
            }
            Warning::LocalPart { username, target } => format!(
                "Vor dem Ziel steht „{username}@“ — das ist nur ein Benutzername. Der Verweis führt zu „{target}“."
            ),
            Warning::Idn { host } => format!(
                "Der Rechnername enthält Sonderzeichen; in ASCII heisst er „{host}“. Buchstaben aus anderen Schriften können wie lateinische aussehen."
            ),
        }
    }
}

impl Prompt {
    pub(crate) fn new(target: String, link_text: Option<&str>) -> Self {
        let Some(parts) = parse(&target) else {
            return Self {
                display: target.clone(),
                target,
                host_position: None,
                warnings: Vec::new(),
            };
        };
        let mut warnings = Vec::new();
        let target_domain = registrable(&parts.host);
        if let Some(named) = link_text.and_then(domain_in_text)
            && registrable(&named) != target_domain
        {
            warnings.push(Warning::ForeignDomain {
                named,
                target: parts.host.clone(),
            });
        }
        if let Some(username) = &parts.username
            && domain_in_text(username).is_some()
        {
            warnings.push(Warning::LocalPart {
                username: username.clone(),
                target: parts.host.clone(),
            });
        }
        if parts.idn {
            warnings.push(Warning::Idn {
                host: parts.host.clone(),
            });
        }
        let front = format!(
            "{}{}",
            parts.schema,
            parts
                .username
                .as_ref()
                .map(|username| format!("{username}@"))
                .unwrap_or_default()
        );
        let display = format!("{front}{}{}", parts.host, parts.rest);
        Self {
            target,
            host_position: Some(front.len()..front.len() + parts.host.len()),
            display,
            warnings,
        }
    }
}

/// Eine `http(s)`-Adresse in ihren Teilen.
#[derive(Debug, PartialEq, Eq)]
struct AddressParts {
    /// `https://`
    schema: String,
    username: Option<String>,
    /// Klein, in ASCII (`xn--…` für Sonderzeichen).
    host: String,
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
fn parse(address: &str) -> Option<AddressParts> {
    let url = url::Url::parse(address.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_owned();
    if host.is_empty() {
        return None;
    }
    let username = match (url.username(), url.password()) {
        ("", None) => None,
        (name, None) => Some(name.to_owned()),
        (name, Some(password)) => Some(format!("{name}:{password}")),
    };
    let idn = host.split('.').any(|mark| mark.starts_with("xn--"));
    Some(AddressParts {
        schema: format!("{}://", url.scheme()),
        username,
        rest: url[url::Position::AfterHost..].to_owned(),
        host,
        idn,
    })
}

/// Ein Rechnername klein und in ASCII (`bücher.de` → `xn--bcher-kva.de`),
/// nach UTS #46 über `idna` — wie im Browser. Was `idna` ablehnt, bleibt
/// klein geschrieben stehen.
fn as_ascii(host: &str) -> String {
    idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_lowercase())
}

/// Zweistufige öffentliche Endungen, unter denen man selbst registriert
/// (`example.co.uk`). Bewusst kurz und bewusst **ohne Public Suffix List**:
/// Fehlt eine Endung, vergleicht die Prüfung darunter zu grob; das Ziel
/// steht in der Rückfrage trotzdem immer vollständig da.
const TWO_STEP: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk", "com.au",
    "net.au", "org.au", "edu.au", "gov.au", "co.nz", "org.nz", "co.jp", "ne.jp", "or.jp", "ac.jp",
    "co.at", "or.at", "gv.at", "ac.at", "com.br", "com.tr", "com.cn", "com.mx", "co.za", "co.in",
    "com.sg", "com.hk", "co.kr", "com.ar", "com.pl", "co.il", "com.ua", "co.id", "com.my",
];

/// Die registrierbare Domain (eTLD+1) eines Rechners in ASCII:
/// `login.bank.de` → `bank.de`, `shop.example.co.uk` → `example.co.uk`.
/// Eine IP-Adresse ist sie selbst.
fn registrable(host: &str) -> String {
    let host = as_ascii(host.trim_end_matches('.'));
    let is_ip = host.starts_with('[')
        || host
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    if is_ip {
        return host;
    }
    let marks: Vec<&str> = host.split('.').collect();
    let n = marks.len();
    let last_two = if n >= 2 {
        marks[n - 2..].join(".")
    } else {
        host.clone()
    };
    let depth = if TWO_STEP.contains(&last_two.as_str()) {
        3
    } else {
        2
    };
    marks[n.saturating_sub(depth)..].join(".")
}

/// Endungen, die im Linktext eher eine Datei meinen als eine Domain.
const FILE_EXTENSIONS: &[&str] = &[
    "pdf", "jpg", "jpeg", "png", "gif", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv",
    "html", "htm", "php", "ics", "vcf", "eml",
];

/// Die erste Domain, die ein Text nennt: als Adresse (`https://…`), als
/// Mailadresse (`info@bank.de`) oder nackt (`www.bank.de`, `bank.de`) — in
/// ASCII.
pub(crate) fn domain_in_text(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let word = word.trim_matches(|chars: char| {
            !chars.is_alphanumeric() && !matches!(chars, '/' | ':' | '.' | '-' | '@' | '_')
        });
        let word = word.trim_end_matches(['.', ':', '/']);
        if word.contains("://") {
            return parse(word).map(|parts| parts.host);
        }
        let host = word.rsplit_once('@').map_or(word, |(_, host)| host);
        let host = host.split(['/', '?', '#', ':']).next().unwrap_or_default();
        let (front, extension) = host.rsplit_once('.')?;
        let is_domain = !front.is_empty()
            && extension.chars().count() >= 2
            && extension.chars().all(char::is_alphabetic)
            && !FILE_EXTENSIONS.contains(&extension.to_lowercase().as_str())
            && host
                .chars()
                .all(|chars| chars.is_alphanumeric() || matches!(chars, '.' | '-'))
            && !host.split('.').any(str::is_empty);
        is_domain.then(|| as_ascii(host))
    })
}

/// Die Schicht über dem Lesebereich. Ein Klick daneben oder Esc schliesst.
pub(crate) fn draw_prompt(question: &Prompt, cx: &mut Context<Mailbox>) -> AnyElement {
    let theme = cx.theme();
    let target = question.target.clone();
    let copy_target = question.target.clone();
    let warned = !question.warnings.is_empty();

    // Das Ziel mit hervorgehobenem Rechner.
    let mut row = div()
        .text_sm()
        .whitespace_normal()
        .text_color(theme.muted_foreground);
    let display = SharedString::from(question.display.clone());
    row = match question.host_position.clone() {
        Some(position) => row.child(StyledText::new(display).with_highlights([(
            position,
            HighlightStyle {
                color: Some(theme.foreground),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
        )])),
        None => row.child(display),
    };

    let warnings = question.warnings.iter().map(|warning| {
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
                    .child(warning.text()),
            )
    });

    let card = v_flex()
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
        .child(row.min_w_0())
        .children(warnings)
        .child(
            h_flex()
                .gap_2()
                .justify_end()
                .child(
                    Button::new("verweis-abbrechen")
                        .ghost()
                        .small()
                        .label("Abbrechen")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.link_question = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("verweis-kopieren")
                        .outline()
                        .small()
                        .label("Adresse kopieren")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_target.clone()));
                            this.link_question = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("verweis-oeffnen")
                        .when(warned, |button| button.danger())
                        .when(!warned, |button| button.primary())
                        .small()
                        .label("Im Browser öffnen")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            cx.open_url(&target);
                            this.link_question = None;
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
        .on_click(cx.listener(|this, _, _window, cx| {
            this.link_question = None;
            cx.notify();
        }))
        .child(card)
        .into_any_element()
}

/// Unten links das Ziel des Verweises unter dem Zeiger — wie in jedem
/// Browser und Mailprogramm, und aus demselben Grund wie die Rückfrage:
/// Man sieht vor dem Klick, wohin er führt (#734).
pub(crate) fn status_row(target: String, cx: &mut Context<Mailbox>) -> AnyElement {
    let theme = cx.theme();
    // Auch hier der Rechner in ASCII.
    let target = Prompt::new(target, None).display;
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
        .child(target)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::{Prompt, Warning, as_ascii, domain_in_text, parse, registrable};

    fn host(address: &str) -> Option<String> {
        parse(address).map(|parts| parts.host)
    }

    #[test]
    fn host_without_user_and_port() {
        assert_eq!(host("https://Bank.de/login").as_deref(), Some("bank.de"));
        assert_eq!(host("http://bank.de:8080?x").as_deref(), Some("bank.de"));
        assert_eq!(
            host("https://bank.de@boese.example/x").as_deref(),
            Some("boese.example")
        );
        assert_eq!(host("https://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(host("mailto:a@b.de"), None);
        assert_eq!(host("javascript:alert(1)"), None);
    }

    /// `idna` kodiert nach RFC 3492 — hier mitgeprüft, weil die Anzeige
    /// in der Rückfrage davon abhängt.
    #[test]
    fn punycode_per_rfc_3492() {
        assert_eq!(as_ascii("bücher.de"), "xn--bcher-kva.de");
        assert_eq!(as_ascii("MÜNCHEN.de"), "xn--mnchen-3ya.de");
        // „pаypal“ mit kyrillischem а (U+0430).
        assert_eq!(as_ascii("p\u{430}ypal.com"), "xn--pypal-4ve.com");
        // Beispiel (A) aus RFC 3492, 7.1 (Arabisch).
        assert_eq!(
            as_ascii(
                "\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}"
            ),
            "xn--egbpdaj6bu4bxfgehfvwxn"
        );
    }

    /// Was ein Browser aus einer verbogenen Adresse macht, sieht auch die
    /// Prüfung.
    #[test]
    fn parsed_like_the_browser() {
        // Rückwärtsstrich gilt bei http(s) als Schrägstrich.
        assert_eq!(
            host("https://evil.com\\@sparkasse.de/").as_deref(),
            Some("evil.com")
        );
        // Zahlenform einer IP-Adresse.
        assert_eq!(host("http://0x7f.1/").as_deref(), Some("127.0.0.1"));
        // Tab und Zeilenumbruch fallen weg.
        assert_eq!(host("https://bank\t.de/").as_deref(), Some("bank.de"));
        // Kennwort im Benutzerteil.
        let parts = parse("https://a.de:geheim@evil.com/").unwrap();
        assert_eq!(parts.username.as_deref(), Some("a.de:geheim"));
    }

    #[test]
    fn registrable_domain() {
        assert_eq!(registrable("login.bank.de"), "bank.de");
        assert_eq!(registrable("bank.de"), "bank.de");
        assert_eq!(registrable("sparkasse.de.evil.com"), "evil.com");
        assert_eq!(registrable("shop.example.co.uk"), "example.co.uk");
        assert_eq!(registrable("192.168.1.10"), "192.168.1.10");
        assert_eq!(registrable("localhost"), "localhost");
    }

    #[test]
    fn domain_in_text_finds_what_the_text_claims() {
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
            assert_eq!(domain_in_text(text).as_deref(), domain, "{text}");
        }
    }

    /// Die Verweis-Sicherheit: Wann gewarnt wird und wann nicht.
    #[test]
    fn link_safety() {
        let question = |target: &str, text: Option<&str>| Prompt::new(target.to_owned(), text);
        let foreign = |target: &str, text: &str| {
            question(target, Some(text))
                .warnings
                .iter()
                .any(|warning| matches!(warning, Warning::ForeignDomain { .. }))
        };
        // Dieselbe registrierbare Domain: keine Warnung.
        assert!(!foreign("https://www.sparkasse.de/a", "sparkasse.de"));
        assert!(!foreign("https://login.sparkasse.de/a", "www.sparkasse.de"));
        assert!(!foreign("https://sparkasse.de/a", "Jetzt anmelden"));
        assert!(!foreign("https://shop.example.co.uk/", "www.example.co.uk"));
        // Die Domain im Text als Unterdomain einer fremden.
        assert!(foreign(
            "https://sparkasse.de.evil.com/login",
            "www.sparkasse.de"
        ));
        // Ein vertauschtes Zeichen.
        assert!(foreign("https://paypa1.com/", "paypal.com"));
        // Gleiches Ende ohne Domaingrenze.
        assert!(foreign("https://meinesparkasse.de/", "sparkasse.de"));
        // Fremde Endung unter einer zweistufigen.
        assert!(foreign("https://evil.co.uk/", "example.co.uk"));

        // Benutzerteil vor dem Rechner.
        let username = question("https://sparkasse.de@evil.com/", None);
        assert_eq!(
            username.warnings,
            [Warning::LocalPart {
                username: "sparkasse.de".to_owned(),
                target: "evil.com".to_owned()
            }]
        );
        assert!(foreign(
            "https://sparkasse.de@evil.com/",
            "https://sparkasse.de"
        ));

        // IDN: kyrillisches а in „paypal“. Angezeigt in ASCII, gewarnt.
        let idn = question("https://p\u{430}ypal.com/konto", Some("paypal.com"));
        assert_eq!(idn.display, "https://xn--pypal-4ve.com/konto");
        assert_eq!(
            &idn.display[idn.host_position.clone().unwrap()],
            "xn--pypal-4ve.com"
        );
        assert!(idn.warnings.contains(&Warning::Idn {
            host: "xn--pypal-4ve.com".to_owned()
        }));
        assert!(foreign("https://p\u{430}ypal.com/konto", "paypal.com"));
        // Dieselbe Umlautdomain im Text und im Ziel: nur der IDN-Hinweis.
        let umlaut = question("https://bücher.de/", Some("bücher.de"));
        assert_eq!(
            umlaut.warnings,
            [Warning::Idn {
                host: "xn--bcher-kva.de".to_owned()
            }]
        );

        // Ein harmloser Verweis: Anzeige wie Ziel, nichts zu warnen.
        let harmless = question("https://example.org/a?b=1#c", Some("Mehr lesen"));
        assert_eq!(harmless.display, "https://example.org/a?b=1#c");
        assert!(harmless.warnings.is_empty());
    }

    /// Ab der Stelle `begin` bis zum Ende des Ausdrucks: bis zum `;` oder
    /// `,` auf derselben Klammerebene oder bis zur Klammer, die den
    /// Ausdruck umschliesst (`.child(…html(…).…)`).
    fn expression(source: &str, begin: usize) -> &str {
        let mut depth = 0i32;
        let mut comment = false;
        let mut before = ' ';
        for (position, chars) in source[begin..].char_indices() {
            // Zeilenkommentare zählen nicht: Ein Komma darin beendet nichts.
            if comment {
                comment = chars != '\n';
                before = ' ';
                continue;
            }
            if before == '/' && chars == '/' {
                comment = true;
                continue;
            }
            before = chars;
            match chars {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth < 0 {
                        return &source[begin..begin + position];
                    }
                }
                ';' | ',' if depth == 0 => return &source[begin..begin + position],
                _ => {}
            }
        }
        &source[begin..]
    }

    fn sources(folder: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).expect("Quellordner") {
            let path = entry.expect("Eintrag").path();
            if path.is_dir() {
                sources(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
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
    fn no_link_opens_without_its_own_click() {
        // Zerlegt, damit dieser Test sich nicht selbst findet.
        let starts = [
            concat!("TextView", "::"),
            concat!("RenderContext", "::"),
            concat!("HtmlElement", "::"),
            concat!("MarkdownElement", "::"),
        ];
        let latch = concat!(".on_link", "_click(");
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut found = 0;
        let mut is_open = Vec::new();
        for file in &files {
            let source = std::fs::read_to_string(file).expect("Quelle lesbar");
            for start in starts {
                for (begin, _) in source.match_indices(start) {
                    found += 1;
                    if !expression(&source, begin).contains(latch) {
                        let row = source[..begin].lines().count();
                        is_open.push(format!("{}:{row}", file.display()));
                    }
                }
            }
        }
        // Findet der Test nichts mehr, prüft er nichts mehr.
        assert!(found >= 2, "nur {found} Stellen gefunden");
        assert!(
            is_open.is_empty(),
            "Verweise ohne eigenen Klickweg: {is_open:?}"
        );
    }
}
