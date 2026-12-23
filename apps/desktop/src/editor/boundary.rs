//! The quote boundary (#11800): where the own text ends and the quote of a
//! reply or forward begins.
//!
//! Sending puts the HTML signature exactly there
//! (`mail_core::schreiben::koerper_formatiert`, split at
//! `Schreibdokument::zitat_beginn`). The editor draws it at the same place,
//! so what one sees is what goes out — before, the signature stood under the
//! whole quote in the compose form and went out above it.
//!
//! The host hangs a view into that place (the boundary slot: the signature).
//! Below it the editor draws "•••" to fold the quote away, as Gmail does
//! with "trimmed content". A folded quote still goes out; it is only not
//! drawn. A caret that moves into it unfolds it.

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use mail_core::Schreibdokument;

use super::Schreibfeld;

/// One child of the editor's column, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// A block of the document, by its number.
    Block(usize),
    /// What the host shows at the boundary.
    Slot,
    /// The control that folds the quote.
    Fold,
}

/// Where the quote begins; without a quote the length of the document.
pub(crate) fn quote_boundary(dokument: &Schreibdokument) -> usize {
    dokument.zitat_beginn().min(dokument.bloecke.len())
}

/// The order in which the editor draws the document: the own text, then
/// the slot (if the host set one), then — if there is a quote — the fold
/// control and, unless folded, the quote. The same split as sending.
pub(crate) fn order(dokument: &Schreibdokument, with_slot: bool, folded: bool) -> Vec<Part> {
    let grenze = quote_boundary(dokument);
    let laenge = dokument.bloecke.len();
    let mut teile: Vec<Part> = (0..grenze).map(Part::Block).collect();
    if with_slot {
        teile.push(Part::Slot);
    }
    if grenze < laenge {
        teile.push(Part::Fold);
        if !folded {
            teile.extend((grenze..laenge).map(Part::Block));
        }
    }
    teile
}

impl Schreibfeld {
    /// The view shown at the quote boundary, `None` for none (settings).
    pub(crate) fn set_boundary_slot(&mut self, slot: Option<AnyView>, cx: &mut Context<Self>) {
        self.boundary_slot = slot;
        cx.notify();
    }

    pub(crate) fn fold_quote(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.quote_folded = folded;
        cx.notify();
    }

    /// A caret or selection end in the folded quote unfolds it: one may
    /// not type where one cannot see (arrow keys, Ctrl+End, select all).
    pub(super) fn unfold_for(&mut self, block: usize) {
        if self.quote_folded && block >= quote_boundary(&self.dokument) {
            self.quote_folded = false;
        }
    }

    /// The children of the column in drawing order, from the rows of the
    /// blocks (`zeilen`, one per block). Also gives the positions of the
    /// extra children, so the geometry can drop them again and stay one
    /// row per block.
    pub(super) fn arrange(
        &self,
        mut zeilen: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Vec<usize>) {
        let teile = order(
            &self.dokument,
            self.boundary_slot.is_some(),
            self.quote_folded,
        );
        let mut zeilen: Vec<Option<AnyElement>> = zeilen.drain(..).map(Some).collect();
        let mut kinder = Vec::with_capacity(teile.len());
        let mut extra = Vec::new();
        for teil in teile {
            match teil {
                Part::Block(nummer) => {
                    if let Some(zeile) = zeilen.get_mut(nummer).and_then(Option::take) {
                        kinder.push(zeile);
                    }
                }
                Part::Slot => {
                    if let Some(slot) = &self.boundary_slot {
                        extra.push(kinder.len());
                        kinder.push(div().w_full().py_2().child(slot.clone()).into_any_element());
                    }
                }
                Part::Fold => {
                    extra.push(kinder.len());
                    kinder.push(self.fold_control(cx));
                }
            }
        }
        (kinder, extra)
    }

    fn fold_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let zu = self.quote_folded;
        h_flex()
            .id("zitat-falten")
            .py_1()
            .gap_2()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .px_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().secondary)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("•••"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if zu {
                        "Zitierte Nachricht anzeigen"
                    } else {
                        "Zitat einklappen"
                    }),
            )
            // Not a click on the text: the caret stays where it is.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|feld, _, _, cx| {
                feld.quote_folded = !feld.quote_folded;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// Drops the extra children from the measured rows, so `zeilen[n]` is
/// block `n` again.
pub(super) fn rows_only(mut grenzen: Vec<Bounds<Pixels>>, extra: &[usize]) -> Vec<Bounds<Pixels>> {
    for stelle in extra.iter().rev() {
        if *stelle < grenzen.len() {
            grenzen.remove(*stelle);
        }
    }
    grenzen
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test` macro; this is the ordinary one.
    use core::prelude::v1::test;

    use mail_core::schreibdokument::{Lauf, Schreibblock, neues_dokument, zitat_dokument};

    use super::*;

    const EIGEN: &str = "Eigener Text 11800";
    const SIGNATUR: &str = "Signaturzeile 11800";
    const ZITAT: &str = "Zitatzeile 11800";
    const EINLEITUNG: &str = "Am 23.12.2026 um 03:35 schrieb Anna Berger <anna.berger@localhost>:";

    /// A reply as the compose form opens it, with one own line typed.
    fn antwort() -> Schreibdokument {
        let mut dokument = zitat_dokument(
            true,
            None,
            EINLEITUNG.to_owned(),
            Schreibdokument::aus_klartext(&format!("Hallo,\n\n{ZITAT}\n\nViele Grüße")),
        );
        dokument.bloecke[0] = Schreibblock::absatz(vec![Lauf::text(EIGEN)]);
        dokument
    }

    /// The editor's order as text: blocks by their text, the slot as the
    /// signature it shows.
    fn als_text(dokument: &Schreibdokument, teile: &[Part]) -> Vec<String> {
        teile
            .iter()
            .filter_map(|teil| match teil {
                Part::Block(nummer) => Some(dokument.bloecke[*nummer].text()),
                Part::Slot => Some(SIGNATUR.to_owned()),
                Part::Fold => None,
            })
            .collect()
    }

    /// Where each of the three markers stands in a sequence of text.
    fn stellen(text: &[String]) -> [usize; 3] {
        let finde = |muster: &str| {
            text.iter()
                .position(|zeile| zeile.contains(muster))
                .unwrap_or_else(|| panic!("{muster} fehlt in {text:?}"))
        };
        [finde(EIGEN), finde(SIGNATUR), finde(ZITAT)]
    }

    #[test]
    fn a_reply_draws_own_text_then_signature_then_quote() {
        let dokument = antwort();
        let teile = order(&dokument, true, false);
        let grenze = quote_boundary(&dokument);
        assert!(grenze > 0 && grenze < dokument.bloecke.len());
        let slot = teile.iter().position(|t| *t == Part::Slot).expect("Platz");
        // Everything above the slot is own text, everything below the
        // fold is the quote — the split of `koerper_formatiert`.
        for (stelle, teil) in teile.iter().enumerate() {
            if let Part::Block(nummer) = teil {
                assert_eq!(stelle < slot, *nummer < grenze, "{teile:?}");
            }
        }
        assert_eq!(teile[slot + 1], Part::Fold);
        // The quote starts with its introduction, as in the sent mail.
        assert_eq!(teile[slot + 2], Part::Block(grenze));
        assert_eq!(dokument.bloecke[grenze].text(), EINLEITUNG);
        let [eigen, signatur, zitat] = stellen(&als_text(&dokument, &teile));
        assert!(eigen < signatur && signatur < zitat);
    }

    #[test]
    fn a_folded_quote_is_not_drawn_and_stays_in_the_document() {
        let dokument = antwort();
        let grenze = quote_boundary(&dokument);
        let teile = order(&dokument, true, true);
        assert_eq!(teile.last(), Some(&Part::Fold));
        assert!(
            teile
                .iter()
                .all(|t| !matches!(t, Part::Block(n) if *n >= grenze))
        );
        // Nothing is taken out of what is sent.
        assert!(dokument.als_text().contains(ZITAT));
    }

    #[test]
    fn a_new_mail_has_the_signature_at_the_end_and_nothing_to_fold() {
        let dokument = neues_dokument(None);
        assert_eq!(
            order(&dokument, true, true),
            vec![Part::Block(0), Part::Slot]
        );
        // Without a slot (the signature editor in the settings) only text.
        assert_eq!(order(&dokument, false, false), vec![Part::Block(0)]);
    }

    #[test]
    fn a_forward_puts_the_signature_above_the_forwarded_header() {
        let dokument = zitat_dokument(
            false,
            None,
            "---------- Weitergeleitete Nachricht ----------\nVon: Anna Berger".to_owned(),
            Schreibdokument::aus_klartext(ZITAT),
        );
        let grenze = quote_boundary(&dokument);
        assert!(
            dokument.bloecke[grenze]
                .text()
                .contains("Weitergeleitete Nachricht")
        );
        let teile = order(&dokument, true, false);
        let slot = teile.iter().position(|t| *t == Part::Slot).expect("Platz");
        assert_eq!(teile[slot + 2], Part::Block(grenze));
    }

    #[test]
    fn the_measured_rows_lose_the_extra_children() {
        let zeile = |y: f32| Bounds::new(point(px(0.0), px(y)), size(px(10.0), px(10.0)));
        // Two blocks, slot, fold, one block.
        let gemessen = vec![
            zeile(0.0),
            zeile(10.0),
            zeile(20.0),
            zeile(30.0),
            zeile(40.0),
        ];
        assert_eq!(
            rows_only(gemessen, &[2, 3]),
            vec![zeile(0.0), zeile(10.0), zeile(40.0)]
        );
    }

    /// The keeper's check (#11800): the order the editor shows is the
    /// order in the mail that arrives. Sends to the own GreenMail user
    /// `schreibfenster` (created on first delivery, password = address).
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support -- --ignored \
    ///     the_editor_order_is_the_order_of_the_sent_mail
    /// ```
    #[cfg(feature = "test-support")]
    #[test]
    #[ignore = "braucht GreenMail mit dem Benutzer schreibfenster"]
    fn the_editor_order_is_the_order_of_the_sent_mail() {
        use std::sync::Arc;

        use mail_core::{
            Anmeldeart, Entwurfsinhalt, Koerper, Kontoentwurf, Ordnerrolle, Protokoll, Schreibart,
            Verbindungsdaten, Verschluesselung,
        };

        use crate::konto_einrichten::tests::{Taschentresor, Wegwerf, kern};

        const ADRESSE: &str = "schreibfenster@localhost";
        let verzeichnis = Wegwerf::neu("reihenfolge");
        let kern = kern(&verzeichnis, Arc::new(Taschentresor::default()));
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let dokument = antwort();
        let im_editor = stellen(&als_text(&dokument, &order(&dokument, true, false)));

        let html = laufzeit.block_on(async {
            let konto_id = kern
                .konto_anlegen(Kontoentwurf {
                    beschriftung: "GreenMail".into(),
                    adresse: ADRESSE.into(),
                    absendername: Some("Test Benutzer".into()),
                    protokoll: Protokoll::Imap,
                    verbindung: Verbindungsdaten {
                        host: "localhost".into(),
                        port: 3993,
                        benutzer: ADRESSE.into(),
                        verschluesselung: Verschluesselung::Tls,
                        jmap_sitzung: None,
                        anmeldeart: Anmeldeart::Passwort,
                        anbieter: None,
                        smtp_host: Some("localhost".into()),
                        smtp_port: Some(3465),
                    },
                    geheimnis: ADRESSE.into(),
                })
                .await
                .expect("Konto");
            kern.html_signatur_setzen(konto_id.clone(), format!("<p><b>{SIGNATUR}</b></p>"))
                .await
                .expect("Signatur");
            let zeit = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("Uhr")
                .as_millis();
            let betreff = format!("Reihenfolge {zeit}");
            let id = format!("reihenfolge-{zeit}");
            kern.entwurf_speichern(
                id.clone(),
                1,
                Entwurfsinhalt {
                    konto_id: konto_id.clone(),
                    art: Schreibart::Neu,
                    bezug_nachricht_id: None,
                    an: ADRESSE.into(),
                    kopie: String::new(),
                    blindkopie: String::new(),
                    betreff: betreff.clone(),
                    text: dokument.als_text(),
                    mit_signatur: true,
                    dokument: Some(dokument.clone()),
                },
            )
            .await
            .expect("Entwurf");
            kern.entwurf_senden(id).await.expect("senden");

            let eingang = kern
                .ordner(konto_id)
                .await
                .expect("Ordner")
                .into_iter()
                .find(|ordner| ordner.rolle == Ordnerrolle::Eingang)
                .expect("Eingang")
                .id;
            for _ in 0..40 {
                kern.abgleichen(eingang.clone()).await.expect("abgleichen");
                let zeile = kern
                    .threads(eingang.clone(), None, 50)
                    .await
                    .expect("Gespräche")
                    .zeilen
                    .into_iter()
                    .find(|zeile| zeile.betreff == betreff);
                if let Some(zeile) = zeile {
                    let nachrichten = kern
                        .gespraech(eingang.clone(), zeile.thread_id)
                        .await
                        .expect("Gespräch");
                    if let Some(Koerper::Html { html, .. }) =
                        nachrichten.into_iter().map(|n| n.koerper).next()
                    {
                        return html;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            panic!("die Mail kam nicht an");
        });

        let finde = |muster: &str| {
            html.find(muster)
                .unwrap_or_else(|| panic!("{muster}: {html}"))
        };
        let angekommen = [finde(EIGEN), finde(SIGNATUR), finde(ZITAT)];
        let rang = |stellen: [usize; 3]| {
            let mut rang = [0, 1, 2];
            rang.sort_by_key(|i| stellen[*i]);
            rang
        };
        assert_eq!(rang(im_editor), rang(angekommen), "{html}");
        assert_eq!(rang(angekommen), [0, 1, 2], "{html}");
    }
}
