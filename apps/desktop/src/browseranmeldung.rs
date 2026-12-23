//! „Mit Google anmelden", „Mit Microsoft anmelden", „Neu anmelden".
//!
//! Der Ablauf: Lauscher aufstellen, Anmelde-Adresse vom Kern holen, Browser
//! öffnen, auf die Rückkehr warten, dem Kern ihre Adresse geben.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Anbieter, Angemeldet, Rueckweg};
use tokio::sync::oneshot;

use crate::{Einstellungen, Postfach, leise};

/// So lange wartet die App auf den Browser. Passwort suchen, zweiter Faktor,
/// Zustimmung lesen — das dauert. Der Kern vergisst die Anmeldung ebenfalls
/// nach einer Viertelstunde.
const WARTEN: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Eine laufende Anmeldung im Browser. Fällt sie weg (Abbrechen,
/// Einstellungen zu, anderes Konto), endet auch das Warten.
pub(crate) struct Browserlauf {
    anbieter: Anbieter,
    /// Zum Kopieren, falls sich kein Browser öffnet.
    adresse: Option<String>,
    /// Woran eine späte Antwort erkennt, ob sie noch gemeint ist.
    nummer: u64,
    _abbruch: oneshot::Sender<()>,
}

impl Postfach {
    pub(crate) fn im_browser_anmelden(
        &mut self,
        anbieter: Anbieter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some(einstellungen) = self.einstellungen.as_mut() else {
            return;
        };
        let (abbruch, abgebrochen) = oneshot::channel();
        self.browserlaeufe += 1;
        let nummer = self.browserlaeufe;
        einstellungen.browser = Some(Browserlauf {
            anbieter,
            adresse: None,
            nummer,
            _abbruch: abbruch,
        });
        einstellungen.browser_hinweis = None;
        einstellungen.pruefung = None;
        einstellungen.hinweis = None;
        let konto_id = einstellungen.konto_id.clone();
        cx.notify();

        self.im_kern(
            window,
            cx,
            async move {
                // Ohne Adresse der App: Der Browser zeigt „Zurück zu RustyMail".
                let lauscher = Rueckweg::oeffnen(None).map_err(|fehler| fehler.to_string())?;
                let beginn = kern
                    .anmeldung_beginnen(anbieter, lauscher.umleitung(anbieter), konto_id)
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                Ok::<_, String>((kern, lauscher, beginn))
            },
            move |dies, ergebnis, window, cx| {
                let Some(lauf) = dies.browserlauf(nummer) else {
                    return;
                };
                let (kern, lauscher, beginn) = match ergebnis {
                    Ok(fertig) => fertig,
                    Err(grund) => return dies.browser_gescheitert(nummer, grund),
                };
                lauf.adresse = Some(beginn.adresse.clone());
                cx.open_url(&beginn.adresse);
                dies.im_kern(
                    window,
                    cx,
                    async move {
                        let rueckkehr = tokio::select! {
                            rueckkehr = tokio::time::timeout(WARTEN, lauscher.warten(beginn)) => rueckkehr,
                            _ = abgebrochen => return None,
                        };
                        Some(match rueckkehr {
                            Err(_) => Err("Aus dem Browser kam keine Antwort. Bitte noch einmal \
                                           versuchen."
                                .to_owned()),
                            Ok(Err(fehler)) => Err(format!("Rückkehr aus dem Browser: {fehler}")),
                            Ok(Ok(adresse)) => kern
                                .anmeldung_abschliessen(adresse)
                                .await
                                .map_err(|fehler| fehler.to_string()),
                        })
                    },
                    move |dies, ergebnis, window, cx| match ergebnis {
                        None => {}
                        Some(Ok(fertig)) => dies.browser_angemeldet(nummer, fertig, window, cx),
                        Some(Err(grund)) => {
                            dies.browser_gescheitert(nummer, grund);
                            window.activate_window();
                        }
                    },
                );
            },
        );
    }

    fn browserlauf(&mut self, nummer: u64) -> Option<&mut Browserlauf> {
        self.einstellungen
            .as_mut()?
            .browser
            .as_mut()
            .filter(|lauf| lauf.nummer == nummer)
    }

    fn browser_gescheitert(&mut self, nummer: u64, grund: String) {
        if self.browserlauf(nummer).is_none() {
            return;
        }
        if let Some(einstellungen) = self.einstellungen.as_mut() {
            einstellungen.browser = None;
            einstellungen.browser_hinweis = Some(grund);
        }
    }

    fn browser_angemeldet(
        &mut self,
        nummer: u64,
        fertig: Angemeldet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        // Wer inzwischen woanders ist, wird nicht zurückgeholt. Das Konto
        // gibt es trotzdem, also die Liste in jedem Fall neu lesen.
        let gemeint = self.browserlauf(nummer).is_some();
        if gemeint {
            self.einstellungen_oeffnen(Some(fertig.konto_id.clone()), window, cx);
            if let Some(einstellungen) = self.einstellungen.as_mut() {
                einstellungen.pruefung = Some(fertig.gesundheit);
                einstellungen.browser_hinweis = Some(
                    if fertig.neu {
                        "Konto angelegt."
                    } else {
                        "Neu angemeldet."
                    }
                    .to_owned(),
                );
            }
        }
        self.nebenkonten.remove(&fertig.konto_id);
        self.konten_laden(window, cx);
        if gemeint || self.gewaehltes_konto.as_deref() == Some(fertig.konto_id.as_str()) {
            self.gewaehltes_gespraech = None;
            self.threads.clear();
            self.konto_waehlen(fertig.konto_id, window, cx);
        }
    }

    /// Der Teil der Einstellungen über dem Formular: bei einem neuen Konto
    /// beide Anbieter, bei einem im Browser angemeldeten „Neu anmelden".
    pub(crate) fn browser_block(
        &self,
        einstellungen: &Einstellungen,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let neu = einstellungen.konto_id.is_none();
        if !neu && einstellungen.anbieter.is_none() {
            return None;
        }
        let gesperrt = einstellungen.laedt || einstellungen.laeuft;
        let noetig = self.konten.iter().any(|konto| {
            einstellungen.konto_id.as_deref() == Some(konto.id.as_str())
                && matches!(
                    konto.gesundheit,
                    mail_core::Gesundheit::AnmeldungNoetig { .. }
                )
        });
        let knopf = |id: &'static str, text: String, anbieter: Anbieter, betont: bool| {
            Button::new(id)
                .small()
                .when(betont, |knopf| knopf.primary())
                .when(!betont, |knopf| knopf.outline())
                .disabled(gesperrt)
                .label(text)
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.im_browser_anmelden(anbieter, window, cx)
                }))
        };

        let mut block = v_flex().gap_2().pb_2();
        block = match (&einstellungen.browser, einstellungen.anbieter) {
            (Some(lauf), _) => {
                let adresse = lauf.adresse.clone();
                block
                    .child(div().text_sm().whitespace_normal().child(format!(
                        "Bitte im Browser bei {} anmelden. Danach geht es hier weiter.",
                        lauf.anbieter.name()
                    )))
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(adresse, |zeile, adresse| {
                                zeile.child(
                                    Button::new("browser-adresse")
                                        .outline()
                                        .small()
                                        .label("Kein Browser offen? Adresse kopieren")
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                adresse.clone(),
                                            ))
                                        }),
                                )
                            })
                            .child(
                                Button::new("browser-abbrechen")
                                    .ghost()
                                    .small()
                                    .label("Abbrechen")
                                    .on_click(cx.listener(|dies, _, _window, cx| {
                                        if let Some(einstellungen) = dies.einstellungen.as_mut() {
                                            einstellungen.browser = None;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
            }
            (None, Some(anbieter)) => block
                .child(div().text_sm().whitespace_normal().child(if noetig {
                    mail_core::anmeldung::ANMELDUNG_NOETIG_TEXT.to_owned()
                } else {
                    format!("Angemeldet über {}.", anbieter.name())
                }))
                .child(h_flex().child(knopf(
                    "browser-neu",
                    "Neu anmelden".to_owned(),
                    anbieter,
                    noetig,
                ))),
            (None, None) => block.child(
                h_flex()
                    .gap_2()
                    .child(knopf(
                        "browser-google",
                        "Mit Google anmelden".to_owned(),
                        Anbieter::Google,
                        false,
                    ))
                    .child(knopf(
                        "browser-microsoft",
                        "Mit Microsoft anmelden".to_owned(),
                        Anbieter::Microsoft,
                        false,
                    )),
            ),
        };
        if let Some(hinweis) = &einstellungen.browser_hinweis {
            block = block.child(div().text_sm().whitespace_normal().child(hinweis.clone()));
        }
        if neu {
            block = block.child(leise(
                "Oder ein anderes Postfach mit Server und Passwort:",
                cx,
            ));
        }
        Some(block.into_any_element())
    }
}

/// Stellt den Anbieter „Google" auf einen nachgeahmten Dienst um, wenn
/// `RUSTYMAIL_TEST_OAUTH` gesetzt ist (siehe `docs/oauth_testanbieter.py`).
/// Im ausgelieferten Programm gibt es diese Funktion nicht.
#[cfg(feature = "test-support")]
pub(crate) fn testanbieter(kern: &mail_core::Kern) {
    let Ok(dienst) = std::env::var("RUSTYMAIL_TEST_OAUTH") else {
        return;
    };
    let ersetzt = kern.anbieter_ersetzen(Anbieter::Google, |profil| {
        profil.oauth.id = "test-kennung".to_owned();
        profil.oauth.authorization_endpoint = format!("{dienst}/anmelden");
        profil.oauth.token_endpoint = format!("{dienst}/token");
        profil.imap = ("localhost".to_owned(), 3993);
        profil.smtp = ("localhost".to_owned(), 3465);
        profil.benutzer = std::env::var("RUSTYMAIL_TEST_OAUTH_BENUTZER").ok();
    });
    if let Err(fehler) = ersetzt {
        tracing::error!(%fehler, "Testanbieter nicht eingesetzt");
    }
}
