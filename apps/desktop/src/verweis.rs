//! Die Rückfrage vor dem Öffnen eines Verweises (Idee #735).
//!
//! Sie liegt als Schicht über dem Lesebereich, nicht oben im Gespräch: In
//! einem weit gescrollten Newsletter läge sie dort ausserhalb des Bildes, und
//! der Klick schiene nichts zu tun.
//!
//! Gezeigt wird das echte Ziel mit hervorgehobenem Rechner, und eine Warnung,
//! wenn der sichtbare Text des Verweises eine andere Domain nennt als die,
//! zu der er führt — „www.meine-bank.de", der nach `meine-bank.de.example.ru`
//! geht. Genau davon lebt Phishing. Die Prüfung ist bewusst einfach und ohne
//! Liste öffentlicher Endungen: Sie vergleicht die Domain im Text mit dem
//! Ende des Rechnernamens. Was sie nicht sicher erkennt, sieht man trotzdem,
//! weil das Ziel immer vollständig dasteht.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::{Postfach, Symbol};

/// Ein angeklickter Verweis, der auf Bestätigung wartet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rueckfrage {
    pub ziel: String,
    /// Der Rechner, zu dem das Ziel führt (klein geschrieben).
    pub rechner: Option<String>,
    /// Eine Domain, die der sichtbare Text nennt und die NICHT zum Ziel
    /// passt — dann wird gewarnt.
    pub fremde_domain: Option<String>,
}

impl Rueckfrage {
    pub(crate) fn neu(ziel: String, linktext: Option<&str>) -> Self {
        let rechner = rechner_von(&ziel);
        let fremde_domain = match (linktext.and_then(domain_im_text), &rechner) {
            (Some(genannt), Some(rechner)) if !passt(&genannt, rechner) => Some(genannt),
            _ => None,
        };
        Self {
            ziel,
            rechner,
            fremde_domain,
        }
    }
}

/// Der Rechnername einer `http(s)`-Adresse. Benutzerangaben vor `@` fallen
/// weg (`https://bank.de@example.ru/` führt zu `example.ru`), der Port auch.
pub(crate) fn rechner_von(adresse: &str) -> Option<String> {
    let adresse = adresse.trim();
    let (schema, rest) = adresse.split_once("://")?;
    if !schema.eq_ignore_ascii_case("http") && !schema.eq_ignore_ascii_case("https") {
        return None;
    }
    let autoritaet = rest.split(['/', '?', '#', '\\']).next()?;
    let ohne_benutzer = autoritaet
        .rsplit_once('@')
        .map_or(autoritaet, |(_, rechner)| rechner);
    let rechner = if ohne_benutzer.starts_with('[') {
        // IPv6: bis zur schliessenden Klammer.
        ohne_benutzer
            .split_inclusive(']')
            .next()
            .unwrap_or(ohne_benutzer)
    } else {
        ohne_benutzer.split(':').next().unwrap_or(ohne_benutzer)
    };
    let rechner = rechner.trim_end_matches('.').to_lowercase();
    (!rechner.is_empty()).then_some(rechner)
}

/// Endungen, die im Linktext eher eine Datei meinen als eine Domain.
const DATEIENDUNGEN: &[&str] = &[
    "pdf", "jpg", "jpeg", "png", "gif", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv",
    "html", "htm", "php", "ics", "vcf", "eml",
];

/// Die erste Domain, die ein Text nennt: als Adresse (`https://…`), als
/// Mailadresse (`info@bank.de`) oder nackt (`www.bank.de`, `bank.de`).
pub(crate) fn domain_im_text(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|wort| {
        let wort = wort.trim_matches(|zeichen: char| {
            !zeichen.is_alphanumeric() && !matches!(zeichen, '/' | ':' | '.' | '-' | '@' | '_')
        });
        let wort = wort.trim_end_matches(['.', ':', '/']);
        if wort.contains("://") {
            return rechner_von(wort);
        }
        let rechner = wort.rsplit_once('@').map_or(wort, |(_, rechner)| rechner);
        let rechner = rechner
            .split(['/', '?', '#', ':'])
            .next()
            .unwrap_or_default();
        let (vorne, endung) = rechner.rsplit_once('.')?;
        let ist_domain = !vorne.is_empty()
            && endung.len() >= 2
            && endung.chars().all(char::is_alphabetic)
            && !DATEIENDUNGEN.contains(&endung.to_lowercase().as_str())
            && rechner
                .chars()
                .all(|zeichen| zeichen.is_alphanumeric() || matches!(zeichen, '.' | '-'))
            && !rechner.split('.').any(str::is_empty);
        ist_domain.then(|| rechner.to_lowercase())
    })
}

/// Ob eine genannte Domain zum Rechner passt: gleich, oder eine ist Teil
/// der anderen (`bank.de` und `login.bank.de`). `www.` zählt nicht.
fn passt(genannt: &str, rechner: &str) -> bool {
    let genannt = genannt.strip_prefix("www.").unwrap_or(genannt);
    let rechner = rechner.strip_prefix("www.").unwrap_or(rechner);
    genannt == rechner
        || rechner.ends_with(&format!(".{genannt}"))
        || genannt.ends_with(&format!(".{rechner}"))
}

/// Die Schicht über dem Lesebereich. Ein Klick daneben oder Esc schliesst.
pub(crate) fn rueckfrage_zeichnen(frage: &Rueckfrage, cx: &mut Context<Postfach>) -> AnyElement {
    let theme = cx.theme();
    let ziel = frage.ziel.clone();
    let ziel_kopieren = frage.ziel.clone();

    // Das Ziel mit hervorgehobenem Rechner.
    let mut zeile = div()
        .text_sm()
        .whitespace_normal()
        .text_color(theme.muted_foreground);
    match frage.rechner.as_deref().and_then(|rechner| {
        let klein = frage.ziel.to_lowercase();
        // Der Rechner steht hinter `://` und ggf. einem Benutzer.
        let ab = klein.find("://")? + 3;
        let stelle = ab + klein[ab..].find(rechner)?;
        Some((stelle, stelle + rechner.len()))
    }) {
        Some((anfang, ende)) => {
            let text = SharedString::from(frage.ziel.clone());
            zeile = zeile.child(StyledText::new(text).with_highlights([(
                anfang..ende,
                HighlightStyle {
                    color: Some(theme.foreground),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )]));
        }
        None => zeile = zeile.child(frage.ziel.clone()),
    }

    let warnung = frage.fremde_domain.as_ref().map(|genannt| {
        h_flex()
            .gap_2()
            .p_2()
            .items_start()
            .rounded_md()
            .bg(theme.danger.opacity(0.12))
            .text_color(theme.danger)
            .text_sm()
            .child(Icon::new(Symbol::OctagonAlert).small())
            .child(div().flex_1().whitespace_normal().child(format!(
                "Der Text des Verweises nennt „{genannt}“, er führt aber zu „{}“.",
                frage.rechner.as_deref().unwrap_or("?")
            )))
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
        .child(zeile)
        .children(warnung)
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
                        .when(frage.fremde_domain.is_some(), |knopf| knopf.danger())
                        .when(frage.fremde_domain.is_none(), |knopf| knopf.primary())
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
    use super::{Rueckfrage, domain_im_text, rechner_von};

    #[test]
    fn rechner_ohne_benutzer_und_port() {
        assert_eq!(
            rechner_von("https://Bank.de/login").as_deref(),
            Some("bank.de")
        );
        assert_eq!(
            rechner_von("http://bank.de:8080?x").as_deref(),
            Some("bank.de")
        );
        assert_eq!(
            rechner_von("https://bank.de@boese.example/x").as_deref(),
            Some("boese.example")
        );
        assert_eq!(rechner_von("https://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(rechner_von("mailto:a@b.de"), None);
        assert_eq!(rechner_von("javascript:alert(1)"), None);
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

    #[test]
    fn gewarnt_wird_nur_bei_fremder_domain() {
        let frage = |ziel: &str, text: &str| Rueckfrage::neu(ziel.to_owned(), Some(text));
        assert_eq!(
            frage("https://www.bank.de/a", "bank.de").fremde_domain,
            None
        );
        assert_eq!(
            frage("https://login.bank.de/a", "www.bank.de").fremde_domain,
            None
        );
        assert_eq!(
            frage("https://bank.de/a", "Jetzt anmelden").fremde_domain,
            None
        );
        assert_eq!(
            frage("https://bank.de.boese.example/a", "www.bank.de")
                .fremde_domain
                .as_deref(),
            Some("www.bank.de")
        );
        assert_eq!(
            frage("https://bank.de@boese.example/", "https://bank.de")
                .fremde_domain
                .as_deref(),
            Some("bank.de")
        );
        assert_eq!(
            frage("https://meinebank.de/", "bank.de")
                .fremde_domain
                .as_deref(),
            Some("bank.de"),
            "nur ein gleiches Ende reicht nicht, es muss eine Domaingrenze sein"
        );
        // Ohne Linktext (Klick in der schlichten Ansicht auf eine nackte
        // Adresse) gibt es nichts zu vergleichen.
        assert_eq!(
            Rueckfrage::neu("https://x.de".to_owned(), None).fremde_domain,
            None
        );
    }
}
