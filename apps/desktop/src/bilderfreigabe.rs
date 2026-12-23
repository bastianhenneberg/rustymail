//! Externe Bilder eines Absenders ohne Nachfrage laden (#11657): die Leiste
//! über der Mail und die Liste in den Einstellungen.
//!
//! Ob die Freigabe für eine Nachricht gilt, entscheidet der Kern
//! (`mail_core::bilderfreigabe`) — er weiss, ob der Absender echt ist. Hier
//! wird nur danach gehandelt, und geladen wird wie nach einem Klick
//! (`Postfach::fremdbilder_erlauben`).

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{MessageInfo, RemoteContentPermission, RemoteContentState};

use crate::{Postfach, Symbol, aus_dem_netz, leise, werkzeug};

#[derive(Default)]
pub(crate) struct Bilderfreigaben {
    /// Was der Kern über die Nachrichten des offenen Gesprächs sagt.
    stand: HashMap<String, RemoteContentState>,
    /// Die freigegebenen Absender, für die Einstellungen.
    absender: Vec<String>,
}

impl Bilderfreigaben {
    fn von(&self, nachricht_id: &str) -> Option<&RemoteContentState> {
        self.stand.get(nachricht_id)
    }
}

impl Postfach {
    /// Fragt den Kern nach den Nachrichten des offenen Gesprächs und lädt die
    /// Bilder, die ohne Nachfrage laden dürfen. Nach dem Öffnen, nach dem
    /// Nachziehen und nach jeder Änderung einer Freigabe.
    pub(crate) fn bilderstand_holen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let ids: Vec<String> = self.nachrichten.iter().map(|n| n.id.clone()).collect();
        self.im_kern(
            window,
            cx,
            async move { kern.remote_content_state(ids).await },
            |dies, ergebnis, window, cx| match ergebnis {
                Ok(alle) => {
                    for stand in alle {
                        dies.bilderstand_da(stand, window, cx);
                    }
                }
                // Ohne Auskunft bleiben fremde Bilder aus; „Bilder laden" geht.
                Err(fehler) => tracing::warn!(%fehler, "Bilderfreigaben nicht gelesen"),
            },
        );
    }

    fn bilderstand_da(
        &mut self,
        stand: RemoteContentState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Inzwischen kann ein anderes Gespräch offen sein.
        let id = stand.local_id.clone();
        if !self.nachrichten.iter().any(|nachricht| nachricht.id == id) {
            return;
        }
        let sofort = stand.permission == RemoteContentPermission::Allowed;
        let vorher = self
            .bilderfreigaben
            .stand
            .insert(id.clone(), stand)
            .is_some_and(|alt| alt.permission == RemoteContentPermission::Allowed);
        if sofort && !self.fremdbilder.contains(&id) {
            self.fremdbilder_erlauben(id, window, cx);
        } else if vorher && !sofort {
            self.fremdbilder_sperren(&id, cx);
        }
    }

    /// Das Gegenstück zu `fremdbilder_erlauben`: Die Mail steht wieder ohne
    /// fremde Bilder da, und die Leiste bietet sie an.
    fn fremdbilder_sperren(&mut self, nachricht_id: &str, cx: &mut Context<Self>) {
        self.fremdbilder.remove(nachricht_id);
        self.bilder
            .retain(|(id, quelle), _| id != nachricht_id || !aus_dem_netz(quelle));
        if let Some(original) = self.originale.get_mut(nachricht_id) {
            original.versucht.retain(|quelle| !aus_dem_netz(quelle));
        }
        self.neu_zeichnen(nachricht_id);
        cx.notify();
    }

    /// Gibt einen Absender frei oder nimmt es zurück, und zieht das offene
    /// Gespräch und die Einstellungen nach.
    fn bilderfreigabe_aendern(
        &mut self,
        absender: String,
        immer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move {
                if immer {
                    kern.set_remote_content(absender).await
                } else {
                    kern.remove_remote_content(absender).await
                }
            },
            |dies, ergebnis, window, cx| {
                if let Err(fehler) = ergebnis {
                    tracing::warn!(%fehler, "Bilderfreigabe nicht gespeichert");
                    dies.hinweis = Some(fehler.to_string());
                    return;
                }
                dies.bilderstand_holen(window, cx);
                dies.bilderfreigaben_lesen(window, cx);
            },
        );
    }

    /// Die Liste für die Einstellungen.
    pub(crate) fn bilderfreigaben_lesen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move { kern.remote_content_permissions().await },
            |dies, ergebnis, _window, _cx| match ergebnis {
                Ok(absender) => dies.bilderfreigaben.absender = absender,
                Err(fehler) => tracing::warn!(%fehler, "Bilderfreigaben nicht gelesen"),
            },
        );
    }

    /// Über einer Mail mit externen Bildern. Inline-Bilder zählen nicht. Die
    /// Leiste geht über die ganze Breite, wie die Inhaltsleiste in
    /// Thunderbird und Outlook.
    pub(crate) fn bilderleiste(
        &self,
        stelle: usize,
        nachricht: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let fremde = self.fremde_bildquellen(nachricht).len();
        let stand = self.bilderfreigaben.von(&nachricht.id);
        let freigabe = stand.map_or(RemoteContentPermission::NotAllowed, |stand| {
            stand.permission
        });
        let absender = stand.map(|stand| stand.sender.clone()).unwrap_or_default();
        let geladen = self.fremdbilder.contains(&nachricht.id);
        if fremde == 0 || (geladen && freigabe != RemoteContentPermission::Allowed) {
            return None;
        }

        let text = match (geladen, freigabe) {
            (true, _) => format!("Bilder von {absender} laden automatisch."),
            (false, RemoteContentPermission::Unverified) => format!(
                "Absender nicht bestätigt, Bilder bleiben aus — die Mail nennt {absender}, aber dein Mailserver konnte das nicht bestätigen."
            ),
            (false, _) if fremde == 1 => {
                "1 externes Bild nicht geladen — Laden verrät dem Absender, dass und wann du gelesen hast.".to_owned()
            }
            (false, _) => format!(
                "{fremde} externe Bilder nicht geladen — Laden verrät dem Absender, dass und wann du gelesen hast."
            ),
        };
        let theme = cx.theme();
        let leiste = h_flex()
            .w_full()
            .flex_wrap()
            .gap_3()
            .px_8()
            .py_2()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .whitespace_normal()
                    .child(leise(text, cx)),
            );
        if geladen {
            return Some(
                leiste.child(
                    Button::new(("bilder-nicht-mehr", stelle))
                        .ghost()
                        .xsmall()
                        .label("Nicht mehr automatisch laden")
                        .on_click(cx.listener(move |dies, _, window, cx| {
                            dies.bilderfreigabe_aendern(absender.clone(), false, window, cx)
                        })),
                ),
            );
        }
        let id = nachricht.id.clone();
        let knoepfe = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new(("bilder", stelle))
                    .outline()
                    .xsmall()
                    .label("Bilder laden")
                    .on_click(cx.listener(move |dies, _, window, cx| {
                        dies.fremdbilder_erlauben(id.clone(), window, cx)
                    })),
            )
            .when(
                freigabe == RemoteContentPermission::NotAllowed && !absender.is_empty(),
                |knoepfe| {
                    knoepfe.child(
                        Button::new(("bilder-immer", stelle))
                            .outline()
                            .xsmall()
                            .label(format!("Immer von {} laden", crate::kurz(&absender)))
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                dies.bilderfreigabe_aendern(absender.clone(), true, window, cx)
                            })),
                    )
                },
            );
        Some(leiste.child(knoepfe))
    }

    /// Die Liste in den Einstellungen unter „Lesen“. Gilt für alle Konten
    /// auf diesem Gerät, deshalb nicht im Formular eines Kontos.
    pub(crate) fn bilderfreigaben_zeigen(&self, cx: &mut Context<Self>) -> Div {
        let mut abschnitt = v_flex().gap_1();
        for (nummer, absender) in self.bilderfreigaben.absender.iter().enumerate() {
            let entfernen = absender.clone();
            abschnitt = abschnitt.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_sm()
                            .child(absender.clone()),
                    )
                    .child(
                        werkzeug(("bilderfreigabe", nummer), Symbol::X, "Entfernen")
                            .xsmall()
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                dies.bilderfreigabe_aendern(entfernen.clone(), false, window, cx)
                            })),
                    ),
            );
        }
        abschnitt.child(leise(
            if self.bilderfreigaben.absender.is_empty() {
                "Noch kein Absender. In einer Mail mit externen Bildern: „Immer von … laden“."
            } else {
                "Diese Absender erfahren, wann du ihre Mails öffnest."
            },
            cx,
        ))
    }

    /// Ein anderes Gespräch: Was für das vorige galt, gilt nicht mehr.
    pub(crate) fn bilderstand_leeren(&mut self) {
        self.bilderfreigaben.stand.clear();
    }
}
