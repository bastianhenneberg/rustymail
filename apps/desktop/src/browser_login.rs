//! „Mit Google anmelden", „Mit Microsoft anmelden", „Neu anmelden".
//!
//! Der Ablauf: Lauscher aufstellen, Anmelde-Adresse vom Kern holen, Browser
//! öffnen, auf die Rückkehr warten, dem Kern ihre Adresse geben.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{LoginResult, LoopbackListener, Provider};
use tokio::sync::oneshot;

use crate::{Mailbox, Settings, quiet};

/// So lange wartet die App auf den Browser. Passwort suchen, zweiter Faktor,
/// Zustimmung lesen — das dauert. Der Kern vergisst die Anmeldung ebenfalls
/// nach einer Viertelstunde.
const WAIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Eine laufende Anmeldung im Browser. Fällt sie weg (Abbrechen,
/// Einstellungen zu, anderes Konto), endet auch das Warten.
pub(crate) struct BrowserRun {
    provider: Provider,
    /// Zum Kopieren, falls sich kein Browser öffnet.
    address: Option<String>,
    /// Woran eine späte Antwort erkennt, ob sie noch gemeint ist.
    index: u64,
    _cancel: oneshot::Sender<()>,
}

impl Mailbox {
    pub(crate) fn log_in_with_browser(
        &mut self,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let (cancel, cancelled) = oneshot::channel();
        self.browser_runs += 1;
        let index = self.browser_runs;
        settings.browser = Some(BrowserRun {
            provider,
            address: None,
            index,
            _cancel: cancel,
        });
        settings.browser_hint = None;
        settings.check = None;
        settings.hint = None;
        let account_id = settings.account_id.clone();
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                // Ohne Adresse der App: Der Browser zeigt „Zurück zu RustyMail".
                let listener = LoopbackListener::open(None).map_err(|error| error.to_string())?;
                let begin = core
                    .begin_login(provider, listener.redirect(provider), account_id)
                    .await
                    .map_err(|error| error.to_string())?;
                Ok::<_, String>((core, listener, begin))
            },
            move |this, result, window, cx| {
                let Some(run) = this.browser_run(index) else {
                    return;
                };
                let (core, listener, begin) = match result {
                    Ok(done) => done,
                    Err(reason) => return this.browser_failed(index, reason),
                };
                run.address = Some(begin.address.clone());
                cx.open_url(&begin.address);
                this.in_core(
                    window,
                    cx,
                    async move {
                        let return_ = tokio::select! {
                            return_ = tokio::time::timeout(WAIT, listener.wait(begin)) => return_,
                            _ = cancelled => return None,
                        };
                        Some(match return_ {
                            Err(_) => Err("Aus dem Browser kam keine Antwort. Bitte noch einmal \
                                           versuchen."
                                .to_owned()),
                            Ok(Err(error)) => Err(format!("Rückkehr aus dem Browser: {error}")),
                            Ok(Ok(address)) => core
                                .finish_login(address)
                                .await
                                .map_err(|error| error.to_string()),
                        })
                    },
                    move |this, result, window, cx| match result {
                        None => {}
                        Some(Ok(done)) => this.browser_logged_in(index, done, window, cx),
                        Some(Err(reason)) => {
                            this.browser_failed(index, reason);
                            window.activate_window();
                        }
                    },
                );
            },
        );
    }

    fn browser_run(&mut self, index: u64) -> Option<&mut BrowserRun> {
        self.settings
            .as_mut()?
            .browser
            .as_mut()
            .filter(|run| run.index == index)
    }

    fn browser_failed(&mut self, index: u64, reason: String) {
        if self.browser_run(index).is_none() {
            return;
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.browser = None;
            settings.browser_hint = Some(reason);
        }
    }

    fn browser_logged_in(
        &mut self,
        index: u64,
        done: LoginResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        // Wer inzwischen woanders ist, wird nicht zurückgeholt. Das Konto
        // gibt es trotzdem, also die Liste in jedem Fall neu lesen.
        let meant = self.browser_run(index).is_some();
        if meant {
            self.open_settings(Some(done.account_id.clone()), window, cx);
            if let Some(settings) = self.settings.as_mut() {
                settings.check = Some(done.health);
                settings.browser_hint = Some(
                    if done.new {
                        "Konto angelegt."
                    } else {
                        "Neu angemeldet."
                    }
                    .to_owned(),
                );
            }
        }
        self.other_accounts.remove(&done.account_id);
        self.load_accounts(window, cx);
        if meant || self.selected_account.as_deref() == Some(done.account_id.as_str()) {
            self.selected_thread = None;
            self.threads.clear();
            self.choose_account(done.account_id, window, cx);
        }
    }

    /// Der Teil der Einstellungen über dem Formular: bei einem neuen Konto
    /// beide Anbieter, bei einem im Browser angemeldeten „Neu anmelden".
    pub(crate) fn browser_block(
        &self,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let new = settings.account_id.is_none();
        if !new && settings.provider.is_none() {
            return None;
        }
        let blocked = settings.loading || settings.running;
        let needed = self.accounts.iter().any(|account| {
            settings.account_id.as_deref() == Some(account.id.as_str())
                && matches!(account.health, mail_core::Health::LoginRequired { .. })
        });
        let button = |id: &'static str, text: String, provider: Provider, emphasized: bool| {
            Button::new(id)
                .small()
                .when(emphasized, |button| button.primary())
                .when(!emphasized, |button| button.outline())
                .disabled(blocked)
                .label(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.log_in_with_browser(provider, window, cx)
                }))
        };

        let mut block = v_flex().gap_2().pb_2();
        block = match (&settings.browser, settings.provider) {
            (Some(run), _) => {
                let address = run.address.clone();
                block
                    .child(div().text_sm().whitespace_normal().child(format!(
                        "Bitte im Browser bei {} anmelden. Danach geht es hier weiter.",
                        run.provider.name()
                    )))
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(address, |row, address| {
                                row.child(
                                    Button::new("browser-adresse")
                                        .outline()
                                        .small()
                                        .label("Kein Browser offen? Adresse kopieren")
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                address.clone(),
                                            ))
                                        }),
                                )
                            })
                            .child(
                                Button::new("browser-abbrechen")
                                    .ghost()
                                    .small()
                                    .label("Abbrechen")
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        if let Some(settings) = this.settings.as_mut() {
                                            settings.browser = None;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
            }
            (None, Some(provider)) => block
                .child(div().text_sm().whitespace_normal().child(if needed {
                    mail_core::login::LOGIN_REQUIRED_TEXT.to_owned()
                } else {
                    format!("Angemeldet über {}.", provider.name())
                }))
                .child(h_flex().child(button(
                    "browser-neu",
                    "Neu anmelden".to_owned(),
                    provider,
                    needed,
                ))),
            (None, None) => block.child(
                h_flex()
                    .gap_2()
                    .child(button(
                        "browser-google",
                        "Mit Google anmelden".to_owned(),
                        Provider::Google,
                        false,
                    ))
                    .child(button(
                        "browser-microsoft",
                        "Mit Microsoft anmelden".to_owned(),
                        Provider::Microsoft,
                        false,
                    )),
            ),
        };
        if let Some(hint) = &settings.browser_hint {
            block = block.child(div().text_sm().whitespace_normal().child(hint.clone()));
        }
        if new {
            block = block.child(quiet(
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
pub(crate) fn test_provider(core: &mail_core::Core) {
    let Ok(service) = std::env::var("RUSTYMAIL_TEST_OAUTH") else {
        return;
    };
    let replaced = core.replace_provider(mail_core::Provider::Google, |profile| {
        profile.oauth.id = "test-kennung".to_owned();
        profile.oauth.authorization_endpoint = format!("{service}/anmelden");
        profile.oauth.token_endpoint = format!("{service}/token");
        profile.imap = ("localhost".to_owned(), 3993);
        profile.smtp = ("localhost".to_owned(), 3465);
        profile.username = std::env::var("RUSTYMAIL_TEST_OAUTH_BENUTZER").ok();
    });
    if let Err(error) = replaced {
        tracing::error!(%error, "Testanbieter nicht eingesetzt");
    }
}
