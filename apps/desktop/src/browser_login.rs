//! "Mit Google anmelden", "Mit Microsoft anmelden", "Neu anmelden".
//!
//! The flow: set up the listener, fetch the login address from the core, open
//! the browser, wait for the return, give its address to the core.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{LoginResult, LoopbackListener, Provider};
use tokio::sync::oneshot;

use crate::{Mailbox, Settings, quiet};

/// How long the app waits for the browser. Finding the password, a second
/// factor, reading the consent: that takes time. The core also forgets the
/// login after a quarter of an hour.
const WAIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// A login running in the browser. If it is dropped (cancel, settings
/// closed, another account), the waiting ends too.
pub(crate) struct BrowserRun {
    provider: Provider,
    /// For copying, in case no browser opens.
    address: Option<String>,
    /// How a late answer tells whether it is still meant.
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
                // Without an app address: the browser shows "Zurück zu RustyMail".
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
                            Err(_) => Err(mail_texts::login_no_answer().to_owned()),
                            Ok(Err(error)) => Err(mail_texts::browser_return_failed(error)),
                            Ok(Ok(address)) => core
                                .finish_login(address)
                                .await
                                .map_err(|error| error.to_string()),
                        })
                    },
                    move |this, result, window, cx| match result {
                        None => {}
                        Some(Ok(done)) => this.keep_chosen_area(index, done, window, cx),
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

    /// The area was chosen in the form before the account existed. An account
    /// that was there already keeps its own: this was only a new login.
    fn keep_chosen_area(
        &mut self,
        index: u64,
        done: LoginResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let meant = self.browser_run(index).is_some();
        let area = self
            .settings
            .as_ref()
            .filter(|_| meant && done.new)
            .and_then(Settings::changed_area);
        let (Some(area), Some(core)) = (area, self.core.clone()) else {
            return self.browser_logged_in(index, done, window, cx);
        };
        self.in_core(
            window,
            cx,
            async move {
                let saved = core.set_account_area(done.account_id.clone(), area).await;
                (done, saved)
            },
            move |this, (done, saved), window, cx| {
                this.browser_logged_in(index, done, window, cx);
                if let (Err(error), Some(settings)) = (saved, this.settings.as_mut()) {
                    settings.hint = Some(error.to_string());
                }
            },
        );
    }

    fn browser_logged_in(
        &mut self,
        index: u64,
        done: LoginResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        // Whoever is elsewhere by now is not pulled back. The account exists
        // anyway, so read the list again in any case.
        let meant = self.browser_run(index).is_some();
        if meant {
            self.open_settings(Some(done.account_id.clone()), window, cx);
            if let Some(settings) = self.settings.as_mut() {
                settings.check = Some(done.health);
                settings.browser_hint = Some(
                    if done.new {
                        mail_texts::account_created()
                    } else {
                        mail_texts::logged_in_again()
                    }
                    .to_owned(),
                );
            }
        }
        self.other_accounts.remove(&done.account_id);
        self.watches.forget(&done.account_id);
        self.load_accounts(window, cx);
        if meant || self.selected_account.as_deref() == Some(done.account_id.as_str()) {
            self.selected_thread = None;
            self.threads.clear();
            self.choose_account(done.account_id, window, cx);
        }
    }

    /// The part of the settings above the form: for a new account both
    /// providers, for one logged in through the browser "Neu anmelden".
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
                    .child(
                        div()
                            .text_sm()
                            .whitespace_normal()
                            .child(mail_texts::log_in_at_browser(run.provider.name())),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(address, |row, address| {
                                row.child(
                                    Button::new("browser-adresse") // i18n: keep — element id
                                        .outline()
                                        .small()
                                        .label(mail_texts::no_browser_copy_address())
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                address.clone(),
                                            ))
                                        }),
                                )
                            })
                            .child(
                                Button::new("browser-abbrechen") // i18n: keep — element id
                                    .ghost()
                                    .small()
                                    .label(mail_texts::cancel())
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
                    mail_core::login::login_required_text().to_owned()
                } else {
                    mail_texts::logged_in_via(provider.name())
                }))
                .child(h_flex().child(button(
                    "browser-neu", // i18n: keep — element id
                    mail_texts::log_in_again().to_owned(),
                    provider,
                    needed,
                ))),
            (None, None) => block.child(
                h_flex()
                    .gap_2()
                    .child(button(
                        "browser-google",
                        mail_texts::log_in_with_google().to_owned(),
                        Provider::Google,
                        false,
                    ))
                    .child(button(
                        "browser-microsoft",
                        mail_texts::log_in_with_microsoft().to_owned(),
                        Provider::Microsoft,
                        false,
                    )),
            ),
        };
        if let Some(hint) = &settings.browser_hint {
            block = block.child(div().text_sm().whitespace_normal().child(hint.clone()));
        }
        if new {
            block = block.child(quiet(mail_texts::or_other_mailbox(), cx));
        }
        Some(block.into_any_element())
    }
}

/// Switches the provider "Google" to a fake service when
/// `RUSTYMAIL_TEST_OAUTH` is set (see `docs/oauth_testanbieter.py`).
/// The shipped program does not have this function.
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
        tracing::error!(%error, "test provider not set up");
    }
}
