//! Die HTML-Signatur am Desktop (#11448): Einstellungen je Konto und die
//! Vorschau in der Schreibmaske.
//!
//! Geschrieben wird sie im selben Editor wie Mails (#11452). HTML, wie es
//! aus Outlook, einem Generator oder vom Webdesigner kommt, lässt sich
//! weiter einsetzen oder aus einer Datei laden; der Kern bereinigt es, und
//! danach steht es im Editor. Was der Editor nicht darstellen kann (Tabellen,
//! Layout), bleibt unverändert als Block erhalten — sichtbar umrandet, als
//! Ganzes löschbar, nie still zerlegt. Was ankommt, zeigt die Vorschau,
//! gezeichnet mit derselben Originalansicht wie gelesene Mails (`mail_html`)
//! und immer hell: So sieht sie bei den allermeisten Empfängern aus.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{ComposeDocument, ComposeImage, Signature, SignatureKind};

use crate::editor::{Schreibereignis, Schreibfeld};
use crate::{Gezeichnet, Postfach, bilder_freigeben, kachelbild, leise};

/// So breit wird die Vorschau gezeichnet — etwa die Spalte eines
/// Mailprogramms.
const VORSCHAU_BREITE: f32 = 560.0;

/// Was der Desktop von den Signaturen weiss.
#[derive(Default)]
pub(crate) struct Signaturen {
    /// Der letzte Stand aus dem Kern, je Konto.
    stand: HashMap<String, Signature>,
    /// Die gezeichnete Vorschau, je Konto.
    vorschau: HashMap<String, Vorschau>,
}

struct Vorschau {
    /// Für welches HTML und welche Skala gezeichnet.
    fuer: (String, u32),
    gezeichnet: Option<Gezeichnet>,
}

/// Was in den Einstellungen zur Signatur gehört und nicht im Formular steht.
pub(crate) struct SignaturFormular {
    pub art: SignatureKind,
    /// Die HTML-Signatur im Editor (#11452).
    pub editor: Entity<Schreibfeld>,
    /// HTML-Quelltext zum Einsetzen; offen nach „HTML einfügen …“.
    pub quelltext: Entity<TextareaState>,
    pub quelltext_offen: bool,
    /// Neue Mails dieses Kontos beginnen formatiert (sonst „Nur Text“).
    pub formatiert: bool,
    pub laeuft: bool,
    pub hinweise: Vec<String>,
}

impl SignaturFormular {
    pub(crate) fn neu(window: &mut Window, cx: &mut Context<Postfach>) -> Self {
        let editor = cx.new(|cx| {
            Schreibfeld::new(ComposeDocument::default(), Vec::new(), false, window, cx)
                .platzhalter("Viele Grüße …")
        });
        cx.subscribe(&editor, |dies, _, ereignis, cx| {
            if let Schreibereignis::Hinweis(hinweis) = ereignis {
                dies.signaturformular.hinweise = vec![hinweis.clone()];
                cx.notify();
            }
        })
        .detach();
        Self {
            art: SignatureKind::Text,
            editor,
            quelltext: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("<table>…</table> — HTML der Signatur hier einfügen")
            }),
            quelltext_offen: false,
            formatiert: true,
            laeuft: false,
            hinweise: Vec::new(),
        }
    }

    pub(crate) fn leeren(&mut self, window: &mut Window, cx: &mut App) {
        self.art = SignatureKind::Text;
        self.laeuft = false;
        self.formatiert = true;
        self.quelltext_offen = false;
        self.hinweise.clear();
        self.quelltext
            .update(cx, |feld, cx| feld.set_value("", window, cx));
        self.editor.update(cx, |feld, cx| {
            feld.laden(ComposeDocument::default(), Vec::new(), cx)
        });
    }

    /// Was beim Speichern in den Kern geht: das Dokument und die Bilder, die
    /// seit dem letzten Laden dazukamen.
    pub(crate) fn zum_speichern(&self, cx: &mut App) -> (ComposeDocument, Vec<ComposeImage>) {
        self.editor.update(cx, |feld, _| {
            (feld.dokument().clone(), feld.neue_bilder_nehmen())
        })
    }
}

/// Was eine Aktion in den Einstellungen mit dem Kern tut.
enum Aktion {
    /// Das Dokument aus dem Editor speichern.
    Speichern,
    /// HTML (eingesetzt oder aus einer Datei) bereinigen lassen und danach
    /// im Editor zeigen.
    Einsetzen(String),
    /// Fremde Bilder holen und einbetten.
    BilderHolen,
}

impl Postfach {
    /// Holt die Signatur eines Kontos aus dem Kern. Danach stehen Formular,
    /// Vorschau und eine offene Schreibmaske auf dem neuen Stand.
    pub(crate) fn signatur_laden(
        &mut self,
        konto_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let id = konto_id.clone();
        self.im_kern(
            window,
            cx,
            async move {
                let signatur = kern.signature(id.clone()).await?;
                let formatiert = kern.compose_format(id).await?;
                Ok::<_, mail_core::CoreError>((signatur, formatiert))
            },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok((signatur, formatiert)) => {
                    if dies
                        .einstellungen
                        .as_ref()
                        .is_some_and(|e| e.konto_id.as_deref() == Some(konto_id.as_str()))
                    {
                        dies.signaturformular.formatiert = formatiert;
                    }
                    dies.signatur_steht(konto_id, signatur, true, window, cx)
                }
                Err(fehler) => tracing::warn!(%fehler, "Signatur nicht gelesen"),
            },
        );
    }

    /// Ein neuer Stand aus dem Kern. `formular`: auch das HTML-Feld der
    /// Einstellungen setzen (nach dem Laden und nach dem Übernehmen — dann
    /// steht dort die bereinigte Fassung).
    fn signatur_steht(
        &mut self,
        konto_id: String,
        signatur: Signature,
        formular: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_einstellungen = self
            .einstellungen
            .as_ref()
            .is_some_and(|e| e.konto_id.as_deref() == Some(konto_id.as_str()));
        if in_einstellungen && formular {
            let dokument = signatur
                .html
                .as_deref()
                .map(mail_core::compose_document::from_html)
                .unwrap_or_default();
            let bilder = signatur
                .images
                .iter()
                .map(|bild| ComposeImage {
                    content_id: bild.content_id.clone(),
                    file_name: bild.file_name.clone(),
                    media_type: bild.media_type.clone(),
                    content: bild.content.clone(),
                })
                .collect();
            self.signaturformular
                .editor
                .update(cx, |feld, cx| feld.laden(dokument, bilder, cx));
            self.signaturformular.art = signatur.kind;
        }
        if in_einstellungen {
            self.signaturformular.hinweise = signatur.hints.clone();
        }
        let hat_html = signatur.kind == SignatureKind::Html && signatur.html.is_some();
        if let Some(maske) = self.schreiben.as_mut()
            && maske.konto_id == konto_id
            && hat_html
        {
            maske.html_signatur = true;
        }
        self.signaturen.stand.insert(konto_id.clone(), signatur);
        self.signatur_vorschau_anfordern(konto_id, window, cx);
        cx.notify();
    }

    /// Zeichnet die Vorschau, wenn sich HTML oder Skala geändert haben.
    fn signatur_vorschau_anfordern(
        &mut self,
        konto_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(signatur) = self.signaturen.stand.get(&konto_id) else {
            return;
        };
        let Some(html) = signatur.html.clone() else {
            if let Some(alt) = self.signaturen.vorschau.remove(&konto_id) {
                bilder_freigeben(alt.gezeichnet, window, cx);
            }
            return;
        };
        let skala = window.scale_factor();
        let fuer = (html.clone(), (skala * 100.0) as u32);
        if self
            .signaturen
            .vorschau
            .get(&konto_id)
            .is_some_and(|vorschau| vorschau.fuer == fuer)
        {
            return;
        }
        let vorschau = self
            .signaturen
            .vorschau
            .entry(konto_id.clone())
            .or_insert(Vorschau {
                fuer: fuer.clone(),
                gezeichnet: None,
            });
        vorschau.fuer = fuer.clone();
        let bilder = signatur
            .images
            .iter()
            .map(|bild| {
                (
                    format!("cid:{}", bild.content_id),
                    Arc::new(bild.content.clone()),
                )
            })
            .collect();
        let empfang = self.zeichner.paint(
            format!("signatur:{konto_id}"),
            mail_html::RenderRequest {
                html: Arc::from(format!(
                    "<!DOCTYPE html><html><body style=\"margin:0;font-family:sans-serif\">{html}</body></html>"
                )),
                width: VORSCHAU_BREITE,
                scale: skala,
                images: bilder,
                // Wie beim Empfänger: fast überall hell.
                dark: false,
                // Die Vorschau hat ihren eigenen Rahmen.
                margin: 0.0,
                // Die Vorschau nennt ihre Schrift selbst.
                default_font: mail_html::DefaultFont::default(),
            },
        );
        cx.spawn_in(window, async move |dies, cx| {
            let Ok(darstellung) = empfang.await else {
                return;
            };
            let skala = darstellung.scale;
            let hoehe = darstellung.height;
            let breite = darstellung.width;
            let fehlende = darstellung.missing;
            let kacheln = cx
                .background_spawn(async move {
                    darstellung
                        .tiles
                        .into_iter()
                        .map(|kachel| {
                            let bild = kachelbild(&kachel);
                            (
                                kachel.top as f32 / skala,
                                kachel.width as f32 / skala,
                                kachel.height as f32 / skala,
                                bild,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            dies.update_in(cx, |dies, window, cx| {
                let gezeichnet = Gezeichnet {
                    hoehe,
                    breite,
                    kacheln,
                    fehlende,
                    grund: None,
                };
                match dies.signaturen.vorschau.get_mut(&konto_id) {
                    Some(vorschau) if vorschau.fuer == fuer => {
                        let alt = vorschau.gezeichnet.replace(gezeichnet);
                        bilder_freigeben(alt, window, cx);
                    }
                    // Überholt: inzwischen ein anderes HTML.
                    _ => bilder_freigeben(Some(gezeichnet), window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Die gezeichnete Vorschau auf einem weissen Blatt.
    fn signatur_vorschau(&self, konto_id: &str, cx: &App) -> AnyElement {
        let blatt = div()
            .w(px(VORSCHAU_BREITE + 24.0))
            .max_w_full()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(gpui_kit::rgb(0xffffff))
            // Schmaler als die Signatur (die Einstellungen sind es): seitlich
            // schieben statt abschneiden — sichtbar soll sein, was ankommt.
            .id(SharedString::from(format!("signatur-vorschau-{konto_id}")))
            .overflow_x_scroll();
        let Some(gezeichnet) = self
            .signaturen
            .vorschau
            .get(konto_id)
            .and_then(|vorschau| vorschau.gezeichnet.as_ref())
        else {
            return blatt
                .child(
                    div()
                        .text_sm()
                        .text_color(gpui_kit::rgb(0x5c626c))
                        .child("Wird gezeichnet …"),
                )
                .into_any_element();
        };
        let mut flaeche = div()
            .relative()
            .w(px(VORSCHAU_BREITE))
            .h(px(gezeichnet.hoehe));
        for (oben, breite, hoehe, bild) in &gezeichnet.kacheln {
            flaeche = flaeche.child(
                img(ImageSource::Render(bild.clone()))
                    .absolute()
                    .top(px(*oben))
                    .left_0()
                    .w(px(*breite))
                    .h(px(*hoehe)),
            );
        }
        blatt.child(flaeche).into_any_element()
    }

    /// Der Signaturteil der Einstellungen: wie neue Mails beginnen, dann die
    /// Signatur — Text oder formatiert, formatiert im Editor mit Import und
    /// Vorschau.
    pub(crate) fn signatur_einstellungen(
        &self,
        konto_id: Option<&str>,
        text: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let formular = &self.signaturformular;
        let html = formular.art == SignatureKind::Html;
        let wahl = |id: &'static str, beschriftung: &'static str, gewaehlt: bool| {
            Button::new(id)
                .small()
                .when(gewaehlt, |knopf| knopf.primary())
                .when(!gewaehlt, |knopf| knopf.outline())
                .label(beschriftung)
        };
        let artknopf = |id: &'static str, beschriftung: &'static str, art: SignatureKind| {
            wahl(id, beschriftung, formular.art == art).on_click(cx.listener(
                move |dies, _, _window, cx| {
                    dies.signaturformular.art = art;
                    cx.notify();
                },
            ))
        };
        let schreibweise = |id: &'static str, beschriftung: &'static str, formatiert: bool| {
            wahl(id, beschriftung, formular.formatiert == formatiert).on_click(cx.listener(
                move |dies, _, _window, cx| {
                    dies.signaturformular.formatiert = formatiert;
                    cx.notify();
                },
            ))
        };
        let mut block = v_flex()
            .gap_1()
            .child(leise("Neue Mails schreiben", cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(schreibweise("schreibweise-formatiert", "Formatiert", true))
                    .child(schreibweise("schreibweise-text", "Nur Text", false)),
            )
            .child(div().h(px(6.0)))
            .child(leise("Signatur (steht unter jeder neuen Mail)", cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(artknopf("signatur-text", "Text", SignatureKind::Text))
                    .child(artknopf("signatur-html", "Formatiert", SignatureKind::Html)),
            );
        if !html {
            return block
                .child(Textarea::new(text).h(px(88.0)))
                .into_any_element();
        }

        let gespeichert = konto_id.is_some();
        let fremde = konto_id
            .and_then(|id| self.signaturen.stand.get(id))
            .map(|signatur| signatur.remote_images)
            .unwrap_or(0);
        let bewahrt = formular
            .editor
            .read(cx)
            .dokument()
            .blocks
            .iter()
            .filter(|block| block.is_preserved())
            .count();
        let knopf = |id: &'static str, beschriftung: String| {
            Button::new(id)
                .small()
                .outline()
                .label(beschriftung)
                .disabled(formular.laeuft)
        };
        block = block
            .child(
                div()
                    .h(px(200.0))
                    .w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().input)
                    .bg(cx.theme().background)
                    .overflow_hidden()
                    .child(formular.editor.clone()),
            )
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .when(gespeichert, |leiste| {
                        leiste.child(
                            Button::new("signatur-speichern")
                                .small()
                                .primary()
                                .label("Signatur speichern")
                                .disabled(formular.laeuft)
                                .on_click(cx.listener(|dies, _, window, cx| {
                                    dies.signatur_aktion(Aktion::Speichern, window, cx)
                                })),
                        )
                    })
                    .child(
                        knopf("signatur-einfuegen", "HTML einfügen …".into()).on_click(
                            cx.listener(|dies, _, window, cx| {
                                let formular = &mut dies.signaturformular;
                                formular.quelltext_offen = !formular.quelltext_offen;
                                if formular.quelltext_offen {
                                    formular
                                        .quelltext
                                        .update(cx, |feld, cx| feld.focus(window, cx));
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        knopf("signatur-datei", "Aus Datei laden …".into()).on_click(cx.listener(
                            |dies, _, window, cx| dies.signatur_datei_waehlen(window, cx),
                        )),
                    )
                    .when(fremde > 0, |leiste| {
                        leiste.child(
                            knopf(
                                "signatur-bilder-holen",
                                format!("Bilder übernehmen ({fremde})"),
                            )
                            .disabled(!gespeichert || formular.laeuft)
                            .on_click(cx.listener(
                                |dies, _, window, cx| {
                                    dies.signatur_aktion(Aktion::BilderHolen, window, cx)
                                },
                            )),
                        )
                    }),
            );
        if formular.quelltext_offen {
            block = block
                .child(leise(
                    "HTML aus Outlook, einem Generator oder vom Webdesigner. Skripte, \
                     Formulare und fremdes CSS entfernt RustyMail; danach steht es oben \
                     im Editor und lässt sich weiter bearbeiten.",
                    cx,
                ))
                .child(Textarea::new(&formular.quelltext).h(px(120.0)))
                .child(h_flex().gap_1().child(
                    knopf("signatur-quelltext-ok", "Einsetzen".into()).on_click(cx.listener(
                        |dies, _, window, cx| {
                            let html = dies.signaturformular.quelltext.read(cx).value().to_string();
                            dies.signatur_aktion(Aktion::Einsetzen(html), window, cx)
                        },
                    )),
                ));
        }
        if bewahrt > 0 {
            block = block.child(leise(
                format!(
                    "{bewahrt} Teil(e) mit Tabellen oder Layout bleiben genau so erhalten, \
                     wie sie eingesetzt wurden (gestrichelt umrandet). Der Editor ändert \
                     sie nicht; markieren und löschen entfernt sie als Ganzes."
                ),
                cx,
            ));
        }
        if fremde > 0 {
            block = block.child(leise(
                "Diese Signatur lädt Bilder von einem fremden Server. Viele Empfänger \
                 blockieren das — „Bilder übernehmen“ holt sie einmal und bettet sie ein.",
                cx,
            ));
        }
        for hinweis in &formular.hinweise {
            block = block.child(leise(hinweis.clone(), cx));
        }
        if let Some(id) = konto_id
            && self
                .signaturen
                .stand
                .get(id)
                .is_some_and(|signatur| signatur.html.is_some())
        {
            block = block
                .child(leise(
                    "So sieht sie beim Empfänger aus (gespeicherter Stand):",
                    cx,
                ))
                .child(self.signatur_vorschau(id, cx));
        }
        block.into_any_element()
    }

    /// Wählt eine HTML-Datei und setzt sie ein.
    fn signatur_datei_waehlen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auswahl = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("HTML laden".into()),
        });
        cx.spawn_in(window, async move |dies, cx| {
            let Ok(Ok(Some(pfade))) = auswahl.await else {
                return;
            };
            let Some(pfad) = pfade.into_iter().next() else {
                return;
            };
            let name = pfad
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let gelesen = cx
                .background_spawn(async move {
                    match std::fs::metadata(&pfad) {
                        // Der Kern lehnt grosse Signaturen ohnehin ab.
                        Ok(daten) if daten.len() > 8 * 1024 * 1024 => {
                            Err(format!("„{name}“ ist zu groß für eine Signatur."))
                        }
                        _ => std::fs::read(&pfad)
                            .map(|inhalt| String::from_utf8_lossy(&inhalt).into_owned())
                            .map_err(|f| format!("„{name}“: {f}")),
                    }
                })
                .await;
            dies.update_in(cx, |dies, window, cx| match gelesen {
                Err(grund) => {
                    dies.signaturformular.hinweise = vec![grund];
                    cx.notify();
                }
                Ok(html) => dies.signatur_aktion(Aktion::Einsetzen(html), window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Speichert, setzt HTML ein oder holt fremde Bilder. Danach steht im
    /// Editor, was der Kern gespeichert hat.
    ///
    /// Ein noch nicht angelegtes Konto: Eingesetztes HTML wird nur bereinigt
    /// und in den Editor gestellt; gespeichert wird mit dem Konto.
    fn signatur_aktion(&mut self, aktion: Aktion, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let konto_id = self
            .einstellungen
            .as_ref()
            .and_then(|einstellungen| einstellungen.konto_id.clone());
        if self.signaturformular.laeuft {
            return;
        }
        self.signaturformular.art = SignatureKind::Html;
        let Some(konto_id) = konto_id else {
            if let Aktion::Einsetzen(html) = aktion {
                let eingesetzt = mail_core::compose_document::insert_from_html(&html);
                let formular = &mut self.signaturformular;
                formular.hinweise = eingesetzt.hints;
                formular.quelltext_offen = false;
                formular.editor.update(cx, |feld, cx| {
                    feld.laden(eingesetzt.document, Vec::new(), cx);
                    feld.bilder_als_neu(eingesetzt.images);
                });
            }
            cx.notify();
            return;
        };
        self.signaturformular.laeuft = true;
        let (dokument, bilder) = self.signaturformular.zum_speichern(cx);
        let zurueck = bilder.clone();
        let einsetzen = matches!(aktion, Aktion::Einsetzen(_));
        let id = konto_id.clone();
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                let ergebnis: mail_core::Result<Signature> = match aktion {
                    Aktion::Speichern => kern.set_signature_document(id, dokument, bilder).await,
                    Aktion::Einsetzen(html) => kern.set_html_signature(id, html).await,
                    Aktion::BilderHolen => {
                        async {
                            // Erst den Stand im Editor sichern, sonst holte es die
                            // Bilder zu einem älteren.
                            let gesichert = kern
                                .set_signature_document(id.clone(), dokument, bilder)
                                .await?;
                            let mut geholt = kern.adopt_signature_images(id).await?;
                            geholt.hints.splice(0..0, gesichert.hints);
                            Ok(geholt)
                        }
                        .await
                    }
                };
                ergebnis.map_err(|f| f.to_string())
            },
            move |dies, ergebnis, window, cx| {
                dies.signaturformular.laeuft = false;
                match ergebnis {
                    Ok(signatur) => {
                        if einsetzen {
                            dies.signaturformular.quelltext_offen = false;
                        }
                        dies.signatur_steht(konto_id, signatur, true, window, cx)
                    }
                    Err(grund) => {
                        dies.signaturformular
                            .editor
                            .update(cx, |feld, _| feld.bilder_zurueckgeben(&zurueck));
                        dies.signaturformular.hinweise = vec![grund];
                    }
                }
            },
        );
    }

    /// The signature at the quote boundary of the compose form (#11800):
    /// where it goes out, between the own text and the quote, with the
    /// switch whether it goes along. On a white sheet even in the dark,
    /// because that is how it arrives. Only for an HTML signature — a plain
    /// text signature stands in the text.
    fn signatur_in_maske(&self, postfach: &WeakEntity<Postfach>, cx: &App) -> AnyElement {
        let Some(maske) = self.schreiben.as_ref().filter(|maske| maske.html_signatur) else {
            return div().into_any_element();
        };
        let an = maske.mit_signatur;
        let umschalten = {
            let postfach = postfach.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                postfach
                    .update(cx, |dies, cx| {
                        if let Some(maske) = dies.schreiben.as_mut() {
                            maske.mit_signatur = !maske.mit_signatur;
                        }
                        dies.entwurf_geaendert(window, cx);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let kopf = h_flex()
            .gap_2()
            .items_center()
            .child(leise(if an { "Signatur" } else { "Ohne Signatur" }, cx).text_xs())
            .child(
                Button::new("signatur-mit")
                    .ghost()
                    .xsmall()
                    .label(if an {
                        "Weglassen"
                    } else {
                        "Signatur einfügen"
                    })
                    .tooltip(if an {
                        "Diese Mail ohne Signatur senden"
                    } else {
                        "Die Signatur des Kontos mitsenden"
                    })
                    .on_click(umschalten),
            );
        let mut block = v_flex()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(kopf);
        if an {
            block = block.child(self.signatur_vorschau(&maske.konto_id, cx));
        }
        block.into_any_element()
    }
}

/// The signature as the boundary slot of the compose form's editor. Its own
/// view, so a new preview or the switch redraws only this and not the text.
pub(crate) struct SignaturePlace {
    postfach: WeakEntity<Postfach>,
    _beobachter: Subscription,
}

impl SignaturePlace {
    pub(crate) fn new(postfach: Entity<Postfach>, cx: &mut Context<Self>) -> Self {
        let beobachter = cx.observe(&postfach, |_, _, cx| cx.notify());
        Self {
            postfach: postfach.downgrade(),
            _beobachter: beobachter,
        }
    }
}

impl Render for SignaturePlace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.postfach.upgrade() {
            Some(postfach) => postfach.read(cx).signatur_in_maske(&self.postfach, cx),
            None => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mail_core::{Core, CoreConfig, DraftFile};

    use crate::{Kanalhoerer, Schluesselbund, datenverzeichnis};

    /// Gibt jedem Konto im ECHTEN Datenverzeichnis eine HTML-Signatur mit
    /// Logo — so, wie man sie in den Einstellungen einsetzen würde. Ein
    /// Werkzeug für Bildschirmfotos: Die Dateiauswahl für „Bild einfügen“
    /// braucht ein Portal, das eine Sitzung ohne Bildschirm nicht hat.
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support \
    ///     -- --ignored demo_signatur --nocapture
    /// ```
    #[test]
    #[ignore = "ändert das echte Datenverzeichnis — nur von Hand"]
    fn demo_signatur_setzen() {
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = Core::new(
            CoreConfig {
                data_dir: datenverzeichnis(),
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");
        let logo = include_bytes!("../../../crates/mail-core/tests/data/signature-logo.png");
        laufzeit.block_on(async {
            for konto in kern.accounts().await.expect("lesen") {
                let html = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;border-collapse:collapse"><tr><td style="padding:0 12px 0 0;border-right:2px solid #2E9C7A"><b style="font-size:14px;color:#1F2937">Test Benutzer</b><br><span style="font-size:12px;color:#6B7280">Postfach · RustyMail-Probe</span><br><a href="https://beispiel.de" style="font-size:12px;color:#2E9C7A">beispiel.de</a></td><td style="padding:0 0 0 12px;font-size:12px;color:#6B7280">Tel. 0421 123 456<br>Am Wall 1 · 28195 Bremen</td></tr></table><script>alert(1)</script>"#;
                let signatur = kern
                    .set_html_signature(konto.id.clone(), html.into())
                    .await
                    .expect("setzen");
                println!("{}: {:?}", konto.address, signatur.hints);
                kern.insert_signature_image(
                    konto.id.clone(),
                    DraftFile {
                        file_name: "logo.png".into(),
                        media_type: None,
                        content: logo.to_vec(),
                    },
                )
                .await
                .expect("Bild");
            }
        });
    }
}
