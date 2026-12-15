//! Die HTML-Signatur am Desktop (#11448): Einstellungen je Konto und die
//! Vorschau in der Schreibmaske.
//!
//! Eingabe ist HTML, wie es aus Outlook, einem Generator oder vom
//! Webdesigner kommt — kein Editor. Was der Kern daraus macht (bereinigt,
//! Bilder eingebettet), zeigt die Vorschau, gezeichnet mit derselben
//! Originalansicht wie gelesene Mails (`mail_html`) und immer hell: So sieht
//! sie bei den allermeisten Empfängern aus.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Datei, Signatur, Signaturart};

use crate::{Gezeichnet, Postfach, bilder_freigeben, kachelbild, leise};

/// So breit wird die Vorschau gezeichnet — etwa die Spalte eines
/// Mailprogramms.
const VORSCHAU_BREITE: f32 = 560.0;

/// Was der Desktop von den Signaturen weiss.
#[derive(Default)]
pub(crate) struct Signaturen {
    /// Der letzte Stand aus dem Kern, je Konto.
    stand: HashMap<String, Signatur>,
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
    pub art: Signaturart,
    /// Der HTML-Quelltext, wie er eingesetzt oder geladen wurde.
    pub html: Entity<TextareaState>,
    pub laeuft: bool,
    pub hinweise: Vec<String>,
}

impl SignaturFormular {
    pub(crate) fn neu(window: &mut Window, cx: &mut Context<Postfach>) -> Self {
        Self {
            art: Signaturart::Text,
            html: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("<table>…</table> — HTML der Signatur hier einfügen")
            }),
            laeuft: false,
            hinweise: Vec::new(),
        }
    }

    pub(crate) fn leeren(&mut self, window: &mut Window, cx: &mut App) {
        self.art = Signaturart::Text;
        self.laeuft = false;
        self.hinweise.clear();
        self.html
            .update(cx, |feld, cx| feld.set_value("", window, cx));
    }
}

/// Was eine Aktion in den Einstellungen mit dem Kern tut.
enum Aktion {
    /// Das HTML aus dem Feld übernehmen.
    Uebernehmen,
    /// Erst übernehmen, dann ein Bild anhängen.
    BildEinfuegen(Datei),
    /// Erst übernehmen, dann fremde Bilder holen.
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
            async move { kern.signatur(id).await.map_err(|f| f.to_string()) },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(signatur) => dies.signatur_steht(konto_id, signatur, true, window, cx),
                Err(grund) => tracing::warn!(%grund, "Signatur nicht gelesen"),
            },
        );
    }

    /// Ein neuer Stand aus dem Kern. `formular`: auch das HTML-Feld der
    /// Einstellungen setzen (nach dem Laden und nach dem Übernehmen — dann
    /// steht dort die bereinigte Fassung).
    fn signatur_steht(
        &mut self,
        konto_id: String,
        signatur: Signatur,
        formular: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_einstellungen = self
            .einstellungen
            .as_ref()
            .is_some_and(|e| e.konto_id.as_deref() == Some(konto_id.as_str()));
        if in_einstellungen && formular {
            let html = signatur.html.clone().unwrap_or_default();
            self.signaturformular
                .html
                .update(cx, |feld, cx| feld.set_value(html, window, cx));
            self.signaturformular.art = signatur.art;
        }
        if in_einstellungen {
            self.signaturformular.hinweise = signatur.hinweise.clone();
        }
        let hat_html = signatur.art == Signaturart::Html && signatur.html.is_some();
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
            .bilder
            .iter()
            .map(|bild| {
                (
                    format!("cid:{}", bild.content_id),
                    Arc::new(bild.inhalt.clone()),
                )
            })
            .collect();
        let empfang = self.zeichner.zeichnen(
            format!("signatur:{konto_id}"),
            mail_html::Auftrag {
                html: Arc::from(format!(
                    "<!DOCTYPE html><html><body style=\"margin:0;font-family:sans-serif\">{html}</body></html>"
                )),
                breite: VORSCHAU_BREITE,
                skala,
                bilder,
                // Wie beim Empfänger: fast überall hell.
                dunkel: false,
            },
        );
        cx.spawn_in(window, async move |dies, cx| {
            let Ok(darstellung) = empfang.await else {
                return;
            };
            let skala = darstellung.skala;
            let hoehe = darstellung.hoehe;
            let fehlende = darstellung.fehlende;
            let kacheln = cx
                .background_spawn(async move {
                    darstellung
                        .kacheln
                        .into_iter()
                        .map(|kachel| {
                            let bild = kachelbild(&kachel);
                            (
                                kachel.oben as f32 / skala,
                                kachel.breite as f32 / skala,
                                kachel.hoehe as f32 / skala,
                                bild,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            dies.update_in(cx, |dies, window, cx| {
                let gezeichnet = Gezeichnet {
                    hoehe,
                    kacheln,
                    fehlende,
                    dunkel: false,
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

    /// Der Signaturteil der Einstellungen: Text oder HTML, bei HTML Feld,
    /// Knöpfe und Vorschau.
    pub(crate) fn signatur_einstellungen(
        &self,
        konto_id: Option<&str>,
        text: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let formular = &self.signaturformular;
        let html = formular.art == Signaturart::Html;
        let artknopf = |id: &'static str, beschriftung: &'static str, art: Signaturart| {
            let gewaehlt = formular.art == art;
            Button::new(id)
                .small()
                .when(gewaehlt, |knopf| knopf.primary())
                .when(!gewaehlt, |knopf| knopf.outline())
                .label(beschriftung)
                .on_click(cx.listener(move |dies, _, _window, cx| {
                    dies.signaturformular.art = art;
                    cx.notify();
                }))
        };
        let mut block = v_flex()
            .gap_1()
            .child(leise("Signatur (steht unter jeder neuen Mail)", cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(artknopf("signatur-text", "Text", Signaturart::Text))
                    .child(artknopf(
                        "signatur-html",
                        "HTML mit Bildern",
                        Signaturart::Html,
                    )),
            );
        if !html {
            return block
                .child(Textarea::new(text).h(px(88.0)))
                .into_any_element();
        }

        let gespeichert = konto_id.is_some();
        let fremde = konto_id
            .and_then(|id| self.signaturen.stand.get(id))
            .map(|signatur| signatur.fremde_bilder)
            .unwrap_or(0);
        let knopf = |id: &'static str, beschriftung: String| {
            Button::new(id)
                .small()
                .outline()
                .label(beschriftung)
                .disabled(!gespeichert || formular.laeuft)
        };
        block = block
            .child(leise(
                "HTML aus Outlook, einem Generator oder vom Webdesigner einfügen. \
                 Skripte, Formulare und fremdes CSS entfernt RustyMail beim Übernehmen.",
                cx,
            ))
            .child(Textarea::new(&formular.html).h(px(140.0)))
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(knopf("signatur-uebernehmen", "Übernehmen".into()).on_click(
                        cx.listener(|dies, _, window, cx| {
                            dies.signatur_aktion(Aktion::Uebernehmen, window, cx)
                        }),
                    ))
                    .child(
                        knopf("signatur-datei", "Aus Datei laden …".into()).on_click(cx.listener(
                            |dies, _, window, cx| dies.signatur_datei_waehlen(false, window, cx),
                        )),
                    )
                    .child(
                        knopf("signatur-bild", "Bild einfügen …".into()).on_click(cx.listener(
                            |dies, _, window, cx| dies.signatur_datei_waehlen(true, window, cx),
                        )),
                    )
                    .when(fremde > 0, |leiste| {
                        leiste.child(
                            knopf(
                                "signatur-bilder-holen",
                                format!("Bilder übernehmen ({fremde})"),
                            )
                            .on_click(cx.listener(
                                |dies, _, window, cx| {
                                    dies.signatur_aktion(Aktion::BilderHolen, window, cx)
                                },
                            )),
                        )
                    }),
            );
        if !gespeichert {
            block = block.child(leise(
                "Bilder einfügen geht, sobald das Konto gespeichert ist.",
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
                .child(leise("So sieht sie beim Empfänger aus:", cx))
                .child(self.signatur_vorschau(id, cx));
        }
        block.into_any_element()
    }

    /// Wählt eine HTML-Datei (`bild: false`) oder ein Bild.
    fn signatur_datei_waehlen(&mut self, bild: bool, window: &mut Window, cx: &mut Context<Self>) {
        let auswahl = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(if bild { "Bild einfügen" } else { "HTML laden" }.into()),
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
                .unwrap_or_else(|| "bild".to_owned());
            // Grösser liest niemand ein: Der Kern lehnt über 1 MB ohnehin ab.
            let gelesen = match std::fs::metadata(&pfad) {
                Ok(daten) if daten.len() > 8 * 1024 * 1024 => {
                    Err(format!("„{name}“ ist zu groß für eine Signatur."))
                }
                _ => std::fs::read(&pfad).map_err(|f| format!("„{name}“: {f}")),
            };
            dies.update_in(cx, |dies, window, cx| match gelesen {
                Err(grund) => {
                    dies.signaturformular.hinweise = vec![grund];
                    cx.notify();
                }
                Ok(inhalt) if bild => dies.signatur_aktion(
                    Aktion::BildEinfuegen(Datei {
                        dateiname: name,
                        medientyp: None,
                        inhalt,
                    }),
                    window,
                    cx,
                ),
                Ok(inhalt) => {
                    let html = String::from_utf8_lossy(&inhalt).into_owned();
                    dies.signaturformular
                        .html
                        .update(cx, |feld, cx| feld.set_value(html, window, cx));
                    dies.signatur_aktion(Aktion::Uebernehmen, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Übernimmt das HTML aus dem Feld und tut danach, was die Aktion will.
    /// Immer erst übernehmen: Sonst ginge ein noch nicht übernommener Stand
    /// im Feld verloren, wenn ein Bild ans gespeicherte HTML gehängt wird.
    fn signatur_aktion(&mut self, aktion: Aktion, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some(konto_id) = self
            .einstellungen
            .as_ref()
            .and_then(|einstellungen| einstellungen.konto_id.clone())
        else {
            return;
        };
        if self.signaturformular.laeuft {
            return;
        }
        self.signaturformular.laeuft = true;
        self.signaturformular.art = Signaturart::Html;
        let html = self.signaturformular.html.read(cx).value().to_string();
        let id = konto_id.clone();
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                let mut signatur = kern
                    .html_signatur_setzen(id.clone(), html)
                    .await
                    .map_err(|f| f.to_string())?;
                let hinweise = std::mem::take(&mut signatur.hinweise);
                let mut signatur = match aktion {
                    Aktion::Uebernehmen => signatur,
                    Aktion::BildEinfuegen(datei) => kern
                        .signatur_bild_einfuegen(id, datei)
                        .await
                        .map_err(|f| f.to_string())?,
                    Aktion::BilderHolen => kern
                        .signatur_bilder_uebernehmen(id)
                        .await
                        .map_err(|f| f.to_string())?,
                };
                signatur.hinweise.splice(0..0, hinweise);
                Ok::<_, String>(signatur)
            },
            move |dies, ergebnis, window, cx| {
                dies.signaturformular.laeuft = false;
                match ergebnis {
                    Ok(signatur) => dies.signatur_steht(konto_id, signatur, true, window, cx),
                    Err(grund) => dies.signaturformular.hinweise = vec![grund],
                }
            },
        );
    }

    /// Unter dem Text der Schreibmaske: die Signatur als Vorschau und der
    /// Schalter, ob sie mitgeht. Nur bei einer HTML-Signatur — eine
    /// Klartext-Signatur steht im Text.
    pub(crate) fn signatur_in_maske(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let maske = self.schreiben.as_ref()?;
        if !maske.html_signatur {
            return None;
        }
        let an = maske.mit_signatur;
        let mut block = v_flex().gap_1().child(
            h_flex().gap_2().items_center().child(
                Button::new("signatur-mit")
                    .ghost()
                    .xsmall()
                    .selected(an)
                    .label(if an {
                        "✓ Signatur anhängen"
                    } else {
                        "Signatur anhängen"
                    })
                    .on_click(cx.listener(|dies, _, window, cx| {
                        if let Some(maske) = dies.schreiben.as_mut() {
                            maske.mit_signatur = !maske.mit_signatur;
                        }
                        dies.entwurf_geaendert(window, cx);
                        cx.notify();
                    })),
            ),
        );
        if an {
            block = block.child(self.signatur_vorschau(&maske.konto_id, cx));
        } else {
            block = block.child(leise("Diese Mail geht ohne Signatur.", cx));
        }
        Some(block.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mail_core::{Datei, Einrichtung, Kern};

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
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: datenverzeichnis(),
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");
        let logo = include_bytes!("../../../crates/mail-core/tests/daten/signatur-logo.png");
        laufzeit.block_on(async {
            for konto in kern.konten().await.expect("lesen") {
                let html = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;border-collapse:collapse"><tr><td style="padding:0 12px 0 0;border-right:2px solid #2E9C7A"><b style="font-size:14px;color:#1F2937">Test Benutzer</b><br><span style="font-size:12px;color:#6B7280">Postfach · RustyMail-Probe</span><br><a href="https://beispiel.de" style="font-size:12px;color:#2E9C7A">beispiel.de</a></td><td style="padding:0 0 0 12px;font-size:12px;color:#6B7280">Tel. 0421 123 456<br>Am Wall 1 · 28195 Bremen</td></tr></table><script>alert(1)</script>"#;
                let signatur = kern
                    .html_signatur_setzen(konto.id.clone(), html.into())
                    .await
                    .expect("setzen");
                println!("{}: {:?}", konto.adresse, signatur.hinweise);
                kern.signatur_bild_einfuegen(
                    konto.id.clone(),
                    Datei {
                        dateiname: "logo.png".into(),
                        medientyp: None,
                        inhalt: logo.to_vec(),
                    },
                )
                .await
                .expect("Bild");
            }
        });
    }
}
