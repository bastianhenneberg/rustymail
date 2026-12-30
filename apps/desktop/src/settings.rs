//! The settings (#11742): the sections on the left, on the right one page per
//! section with a heading, groups and short explanations.
//!
//! What applies to an account is on that account's page. What applies to the
//! program on this device (appearance, reading, notifications) has a page of
//! its own each. Before, both stood one below the other in a narrow column
//! next to the account form, and one had to search whether a setting belonged
//! to the account or to the device.
//!
//! When opened, the settings replace the whole window: the folder sidebar
//! next to them was a second navigation that had nothing to do with this one.
//! The way back is at the top left, where "Neue E-Mail" usually is.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AccountArea, AuthMethod, Health, MailProtocol, TlsMode};

use crate::{ColorMode, ColorScheme, Form, Mailbox, Settings, Symbol, mail_font, quiet};

/// Which page is on the right. An account is not a section of its own but
/// `Account` with the settings' `account_id`; `None` means a new account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Section {
    #[default]
    Account,
    Appearance,
    Reading,
    Notifications,
    /// The mailbox assistant (`assistant_settings.rs`).
    Assistant,
}

impl Section {
    /// The sections that apply to the whole program, in the order of the
    /// navigation.
    fn general() -> [(Section, Symbol, &'static str); 4] {
        [
            (
                Section::Appearance,
                Symbol::Palette,
                mail_texts::appearance(),
            ),
            (Section::Reading, Symbol::BookOpen, mail_texts::reading()),
            (
                Section::Notifications,
                Symbol::Bell,
                mail_texts::notifications(),
            ),
            (
                Section::Assistant,
                Symbol::Sparkles,
                mail_texts::assistant(),
            ),
        ]
    }
}

/// How an account is doing, in words and as a tone for the dot in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Good,
    Warning,
    Error,
    Quiet,
}

fn account_state(health: &Health) -> (&'static str, Tone) {
    match health {
        Health::Good => (mail_texts::account_connected(), Tone::Good),
        Health::Degraded { .. } => (mail_texts::account_shaky(), Tone::Warning),
        Health::Broken { .. } => (mail_texts::account_broken(), Tone::Error),
        Health::LoginRequired { .. } => (mail_texts::account_login_needed(), Tone::Error),
        Health::Unknown => (mail_texts::account_not_checked(), Tone::Quiet),
    }
}

/// Header of a page: title, below it one sentence on what it is about.
pub(crate) fn page_header(
    title: impl Into<SharedString>,
    subline: impl IntoElement,
    cx: &App,
) -> Div {
    v_flex()
        .gap_1()
        .pb_5()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(title.into()),
        )
        .child(subline)
}

pub(crate) fn subline(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .whitespace_normal()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A group on a page: heading, optionally an explanation, below it the
/// controls. A line separates groups.
pub(crate) fn group(title: &'static str, explanation: Option<&'static str>, cx: &App) -> Div {
    v_flex()
        .gap_3()
        .py_5()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
                .when_some(explanation, |header, text| {
                    header.child(quiet(text, cx).whitespace_normal())
                }),
        )
}

/// An input field with a label above it.
fn field(label: impl Into<SharedString>, status: &Entity<InputState>, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.into()),
        )
        .child(crate::text_field::text_field(
            status,
            Input::new(status).small(),
        ))
}

/// A label above a select, as for a field.
pub(crate) fn labelled(label: &'static str, content: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .items_start()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(content)
}

/// The colored dot in front of an account state.
fn state_dot(tone: Tone, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .size(px(8.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(match tone {
            Tone::Good => theme.success,
            Tone::Warning => theme.warning,
            Tone::Error => theme.danger,
            Tone::Quiet => theme.muted_foreground,
        })
}

impl Mailbox {
    /// Choose a page. A click on the account whose form is already open (or
    /// on "Konto hinzufügen" while the new one is open) does not reload;
    /// otherwise a half-typed change would be lost just because one briefly
    /// looked at the appearance.
    fn show_account_settings(
        &mut self,
        account_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.settings.as_mut() {
            Some(settings) if settings.account_id == account_id => {
                settings.section = Section::Account;
                cx.notify();
            }
            _ => self.open_settings(account_id, window, cx),
        }
    }

    fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(settings) = self.settings.as_mut() {
            settings.section = section;
            cx.notify();
        }
    }

    /// A choice among a few fixed options as a row of buttons: the chosen
    /// one is primary, the rest outlined, as for the signature.
    pub(crate) fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Mailbox, T, &mut Window, &mut Context<Mailbox>) + 'static,
    ) -> Div {
        let choose = std::rc::Rc::new(choose);
        h_flex()
            .gap_1()
            .children(options.iter().enumerate().map(|(index, (value, label))| {
                let (value, chosen) = (*value, *value == current);
                let choose = choose.clone();
                Button::new((id, index))
                    .small()
                    .when(chosen, |button| button.primary())
                    .when(!chosen, |button| button.outline())
                    .label(*label)
                    .on_click(
                        cx.listener(move |this, _, window, cx| choose(this, value, window, cx)),
                    )
            }))
    }

    pub(crate) fn column_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(settings) = &self.settings else {
            return div().into_any_element();
        };
        let (page, bar) = match settings.section {
            Section::Account => {
                let (page, bar) = self.page_account(settings, cx);
                (page, Some(bar))
            }
            Section::Appearance => (self.page_appearance(cx), None),
            Section::Reading => (self.page_reading(cx), None),
            Section::Notifications => (self.page_notifications(cx), None),
            Section::Assistant => (self.page_assistant(cx), None),
        };
        h_flex()
            .flex_1()
            .h_full()
            .child(self.settings_navigation(settings, cx))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(
                        div()
                            // An id of its own per page: another page starts at
                            // the top, not at the scroll position of the previous one.
                            .id(SharedString::from(format!(
                                "einstellungen-seite-{:?}-{}",
                                settings.section,
                                settings.account_id.as_deref().unwrap_or("neu") // i18n: keep — element id
                            )))
                            .flex_1()
                            .overflow_y_scroll()
                            .child(div().px_8().pt_6().pb_4().max_w(px(640.0)).child(page)),
                    )
                    .children(bar),
            )
            .into_any_element()
    }

    /// Left: back to the mail, the accounts, the general sections. Looks like
    /// the folder sidebar, so nobody has to get used to something new.
    fn settings_navigation(&self, settings: &Settings, cx: &mut Context<Self>) -> impl IntoElement {
        let to_account = settings.section == Section::Account;
        let group_header = |text: &'static str, cx: &App| {
            div()
                .px_2()
                .pt_4()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };

        let mut accounts = v_flex()
            .gap_px()
            .child(group_header(mail_texts::accounts(), cx));
        for (index, account) in self.accounts.iter().enumerate() {
            let chosen = to_account && settings.account_id.as_deref() == Some(account.id.as_str());
            let (_, tone) = account_state(&account.health);
            let id = account.id.clone();
            let row = self
                .page_row(
                    ElementId::from(("einst-konto", index)),
                    Symbol::CircleUser,
                    account.label.clone(),
                    0,
                    chosen,
                    cx,
                )
                .when(tone == Tone::Error, |row| {
                    row.child(
                        Icon::new(Symbol::TriangleAlert)
                            .xsmall()
                            .text_color(cx.theme().warning),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_account_settings(Some(id.clone()), window, cx)
                }));
            accounts = accounts.child(row);
        }
        accounts = accounts.child(
            self.page_row(
                ElementId::from("konto-neu"), // i18n: keep — element id
                Symbol::Plus,
                mail_texts::add_account().to_owned(),
                0,
                to_account && settings.account_id.is_none(),
                cx,
            )
            .on_click(
                cx.listener(|this, _, window, cx| this.show_account_settings(None, window, cx)),
            ),
        );

        let mut general = v_flex()
            .gap_px()
            .child(group_header(mail_texts::settings_general(), cx));
        for (section, symbol, name) in Section::general() {
            general = general.child(
                self.page_row(
                    ElementId::from(SharedString::from(format!("bereich-{section:?}"))),
                    symbol,
                    name.to_owned(),
                    0,
                    settings.section == section,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_section(section, cx);
                    if section == Section::Assistant {
                        this.open_assistant_settings(window, cx);
                    }
                })),
            );
        }

        let theme = cx.theme();
        v_flex()
            .w(px(self.widths().sidebar))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(
                div().p_3().child(
                    Button::new("zur-post") // i18n: keep — element id
                        .outline()
                        .w_full()
                        .icon(Symbol::ArrowLeft)
                        .label(mail_texts::back_to_mail())
                        .on_click(cx.listener(|this, _, _window, cx| this.close_settings(cx))),
                ),
            )
            .child(
                div()
                    .id("einstellungen-navigation")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(v_flex().px_2().pb_3().child(accounts).child(general)),
            )
    }

    /// An account: sender, server, signature, removal. Save and check sit in
    /// a bar below the page, so they do not only show up after scrolling.
    fn page_account(
        &self,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let browser_block = self.browser_block(settings, cx);
        let signature_block =
            self.signature_settings(settings.account_id.as_deref(), &self.fields.signature, cx);
        let fields = &self.fields;
        let jmap = settings.protocol == MailProtocol::Jmap;
        let new = settings.account_id.is_none();
        let blocked = settings.loading || settings.running;
        let account = settings
            .account_id
            .as_deref()
            .and_then(|id| self.accounts.iter().find(|account| account.id == id));

        // Header: name of the account, below it address and state.
        let header = match account {
            Some(account) => {
                let (status, tone) = account_state(&account.health);
                page_header(
                    account.label.clone(),
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(account.address.clone())
                        .child("·")
                        .child(state_dot(tone, cx))
                        .child(status),
                    cx,
                )
            }
            None => page_header(
                if new {
                    mail_texts::add_account()
                } else {
                    mail_texts::account()
                },
                subline(
                    if new {
                        mail_texts::set_up_mailbox_here()
                    } else {
                        mail_texts::loading_ellipsis()
                    },
                    cx,
                ),
                cx,
            ),
        };

        let protocol_choice = self.choice(
            "protokoll",
            &[
                (MailProtocol::Imap, "IMAP + SMTP"), // i18n: keep — protocol names
                (MailProtocol::Jmap, "JMAP"),        // i18n: keep — protocol name
            ],
            settings.protocol,
            cx,
            |this, protocol, window, cx| this.choose_protocol(protocol, window, cx),
        );
        let tls_choice = self.choice(
            "verschluesselung",
            &[(TlsMode::Tls, "TLS"), (TlsMode::Starttls, "STARTTLS")], // i18n: keep — protocol names
            settings.tls_mode,
            cx,
            |this, tls_mode, window, cx| this.choose_tls_mode(tls_mode, window, cx),
        );

        let area_choice = self.choice(
            "area",
            &[
                (AccountArea::Private, mail_texts::area_private()),
                (AccountArea::Business, mail_texts::area_business()),
            ],
            settings.area,
            cx,
            |this, area, _window, cx| {
                if let Some(settings) = this.settings.as_mut() {
                    settings.area = area;
                }
                cx.notify();
            },
        );

        // The area comes first: it applies to both ways of setting up an
        // account, and the browser login creates it without "Speichern".
        let mut page = v_flex().child(header).child(
            group(mail_texts::area(), Some(mail_texts::area_explained()), cx).child(area_choice),
        );
        if let Some(block) = browser_block {
            page = page.child(
                group(
                    if new {
                        mail_texts::log_in_in_browser()
                    } else {
                        mail_texts::login()
                    },
                    (!new).then_some(mail_texts::provider_sets_server()),
                    cx,
                )
                .child(block),
            );
        }

        page = page.child(
            group(
                mail_texts::sender_group(),
                Some(mail_texts::sender_group_hint()),
                cx,
            )
            .child(field(
                mail_texts::sender_name_field(),
                &fields.sender_name,
                cx,
            ))
            .child(field(
                mail_texts::email_address_field(),
                &fields.address,
                cx,
            ))
            .child(field(mail_texts::account_label_field(), &fields.label, cx)),
        );

        // For an account logged in through the browser, server and access
        // belong to the provider; there would only be something to break here.
        if settings.provider.is_none() {
            let mut server = group(
                mail_texts::server_and_login(),
                Some(if jmap {
                    mail_texts::jmap_encryption_hint()
                } else {
                    mail_texts::no_login_without_encryption()
                }),
                cx,
            )
            .child(labelled(mail_texts::protocol(), protocol_choice, cx))
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(field(
                        if jmap {
                            mail_texts::jmap_server()
                        } else {
                            mail_texts::imap_server()
                        },
                        &fields.host,
                        cx,
                    ))
                    .child(div().w(px(150.0)).flex_shrink_0().child(field(
                        mail_texts::port_empty_means(Form::default_port(settings.protocol)),
                        &fields.port,
                        cx,
                    ))),
            )
            .when(!jmap, |server| {
                server.child(labelled(
                    mail_texts::encryption_for_reading(),
                    tls_choice,
                    cx,
                ))
            })
            .when(jmap, |server| {
                server.child(field(
                    mail_texts::session_address_field(),
                    &fields.jmap_session,
                    cx,
                ))
            })
            .child(field(mail_texts::username_field(), &fields.username, cx))
            .child(field(
                if new {
                    mail_texts::password()
                } else {
                    mail_texts::new_password_field()
                },
                &fields.password,
                cx,
            ));
            if settings.auth_method == AuthMethod::XOauth2 {
                server = server.child(quiet(mail_texts::xoauth2_hint(), cx));
            }
            page = page.child(server);

            if !jmap {
                page = page.child(
                    group(
                        mail_texts::outgoing_smtp(),
                        Some(mail_texts::smtp_ports_hint()),
                        cx,
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_end()
                            .child(field(
                                mail_texts::smtp_server_field(),
                                &fields.smtp_host,
                                cx,
                            ))
                            .child(div().w(px(150.0)).flex_shrink_0().child(field(
                                mail_texts::port_empty_means(465),
                                &fields.smtp_port,
                                cx,
                            ))),
                    ),
                );
            }
        }

        page =
            page.child(group(mail_texts::writing_and_signature(), None, cx).child(signature_block));

        // Remove, with a confirmation prompt
        if let Some(account_id) = settings.account_id.clone() {
            let mut danger = group(
                mail_texts::remove_account(),
                Some(mail_texts::remove_account_explanation()),
                cx,
            );
            if settings.remove_question {
                danger = danger
                    .child(div().text_sm().child(mail_texts::really_remove()))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("entfernen-ja") // i18n: keep — element id
                                    .danger()
                                    .small()
                                    .label(mail_texts::yes_remove())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.remove(account_id.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("entfernen-nein") // i18n: keep — element id
                                    .ghost()
                                    .small()
                                    .label(mail_texts::cancel())
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        if let Some(settings) = this.settings.as_mut() {
                                            settings.remove_question = false;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
            } else {
                danger = danger.child(
                    h_flex().child(
                        Button::new("entfernen") // i18n: keep — element id
                            .danger()
                            .small()
                            .label(mail_texts::remove_account_ellipsis())
                            .on_click(cx.listener(|this, _, _window, cx| {
                                if let Some(settings) = this.settings.as_mut() {
                                    settings.remove_question = true;
                                }
                                cx.notify();
                            })),
                    ),
                );
            }
            page = page.child(danger);
        }

        // The bar at the bottom: save, check, and what came of it.
        let theme = cx.theme();
        let result: Option<AnyElement> = match &settings.check {
            Some(Health::Good) => Some(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .text_sm()
                    .text_color(theme.success)
                    .child(Icon::new(Symbol::CircleCheck).small())
                    .child(if jmap {
                        mail_texts::login_works_desktop()
                    } else {
                        mail_texts::login_works_both()
                    })
                    .into_any_element(),
            ),
            Some(
                Health::Broken { reason }
                | Health::Degraded { reason }
                | Health::LoginRequired { reason },
            ) => Some(
                h_flex()
                    .gap_1p5()
                    .items_start()
                    .text_sm()
                    .text_color(theme.danger)
                    .child(Icon::new(Symbol::CircleX).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(reason.clone()),
                    )
                    .into_any_element(),
            ),
            Some(Health::Unknown) | None => None,
        };
        let bar = h_flex()
            .flex_shrink_0()
            .gap_2()
            .items_center()
            .px_8()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                Button::new("einst-speichern") // i18n: keep — element id
                    .primary()
                    .small()
                    .loading(settings.running)
                    .disabled(blocked)
                    .label(if new {
                        mail_texts::create_account()
                    } else {
                        mail_texts::save()
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx))),
            )
            .child(
                Button::new("einst-pruefen") // i18n: keep — element id
                    .outline()
                    .small()
                    .loading(settings.check_running)
                    .disabled(blocked || settings.check_running)
                    .label(mail_texts::check_connection())
                    .on_click(cx.listener(|this, _, window, cx| this.check_settings(window, cx))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .gap_0p5()
                    .children(result)
                    .when_some(settings.hint.clone(), |column, hint| {
                        column.child(div().text_sm().whitespace_normal().child(hint))
                    }),
            );

        (page.into_any_element(), bar.into_any_element())
    }

    fn page_appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        let language = self.choice(
            "language",
            &crate::language_choice::LanguageChoice::all(),
            self.language_choice,
            cx,
            |this, choice, window, cx| this.choose_language(choice, window, cx),
        );
        let light_dark = self.choice(
            "darstellung",
            &ColorMode::all(),
            self.color_mode,
            cx,
            |this, mode, window, cx| this.choose_color_mode(mode, window, cx),
        );
        let color_scheme = self.choice(
            "farbschema",
            &ColorScheme::all(),
            self.color_scheme,
            cx,
            |this, schema, window, cx| this.choose_color_scheme(schema, window, cx),
        );
        let family = self.choice(
            "mailschrift",
            &[
                (mail_html::GenericFamily::SansSerif, mail_texts::font_sans()),
                (mail_html::GenericFamily::Serif, mail_texts::font_serif()),
            ],
            self.mail_font.generic_family,
            cx,
            |this, family, _window, cx| {
                let default = mail_html::DefaultFont {
                    generic_family: family,
                    font: this.mail_font.font.clone(),
                };
                this.choose_mail_font(default, cx)
            },
        );
        let system = (self.color_mode == ColorMode::System).then(|| {
            quiet(
                if cx.theme().is_dark() {
                    mail_texts::system_shows_dark()
                } else {
                    mail_texts::system_shows_light()
                },
                cx,
            )
        });

        v_flex()
            .child(page_header(
                mail_texts::appearance(),
                subline(mail_texts::applies_all_accounts_at_once(), cx),
                cx,
            ))
            .child(
                group(mail_texts::light_or_dark(), None, cx)
                    .child(h_flex().child(light_dark))
                    .children(system),
            )
            .child(group(mail_texts::color_scheme(), None, cx).child(h_flex().child(color_scheme)))
            .child(
                group(
                    mail_texts::mail_font(),
                    Some(mail_texts::mail_font_hint()),
                    cx,
                )
                .child(h_flex().child(family))
                .when_some(self.font_choice.as_ref(), |group, (selection, _)| {
                    group.child(labelled(
                        mail_texts::specific_font(),
                        div().w(px(280.0)).child(
                            Select::new(selection)
                                .small()
                                .placeholder(mail_font::system_default())
                                .menu_width(px(320.0))
                                .search_placeholder(mail_texts::search_font()),
                        ),
                        cx,
                    ))
                }),
            )
            .child(
                group(
                    mail_texts::language_heading(),
                    Some(mail_texts::language_hint()),
                    cx,
                )
                .child(h_flex().child(language)),
            )
            .into_any_element()
    }

    fn page_reading(&self, cx: &mut Context<Self>) -> AnyElement {
        let order = self.choice(
            "time-order",
            &crate::timeline::TimeOrder::all(),
            self.time_order,
            cx,
            |this, order, _window, cx| this.time_order_choose(order, cx),
        );
        v_flex()
            .child(page_header(
                mail_texts::reading(),
                subline(mail_texts::applies_all_accounts(), cx),
                cx,
            ))
            .child(
                group(
                    mail_texts::order_in_conversation(),
                    Some(mail_texts::order_in_conversation_hint()),
                    cx,
                )
                .child(h_flex().child(order)),
            )
            .child(
                group(
                    mail_texts::load_images_automatically(),
                    Some(mail_texts::remote_images_hint()),
                    cx,
                )
                .child(self.show_remote_content_permissions(cx)),
            )
            .into_any_element()
    }

    fn page_notifications(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .child(page_header(
                mail_texts::notifications(),
                subline(mail_texts::applies_this_device(), cx),
                cx,
            ))
            .child(
                group(
                    mail_texts::new_mail(),
                    Some(mail_texts::new_mail_notification_hint()),
                    cx,
                )
                .child(
                    h_flex().child(
                        Switch::new("benachrichtigungen")
                            .checked(self.notifications.on)
                            .label(mail_texts::notify_on_new_mail())
                            .on_click(cx.listener(|this, on: &bool, _window, cx| {
                                this.choose_notifications(*on, cx)
                            })),
                    ),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in `gpui_kit::*`, and its `test` shadows
    // `#[test]` (#7313).
    use super::{Tone, account_state};
    use mail_core::Health;

    /// Every state has its own word, and everything that stops the sync is
    /// red; the warning sign in the navigation depends on it.
    #[test]
    fn every_account_state_has_word_and_tone() {
        let reason = || "x".to_owned();
        let cases = [
            (Health::Good, Tone::Good),
            (Health::Degraded { reason: reason() }, Tone::Warning),
            (Health::Broken { reason: reason() }, Tone::Error),
            (Health::LoginRequired { reason: reason() }, Tone::Error),
            (Health::Unknown, Tone::Quiet),
        ];
        let mut words = Vec::new();
        for (health, tone) in cases {
            let (word, received) = account_state(&health);
            assert_eq!(received, tone, "{health:?}");
            words.push(word);
        }
        words.sort();
        words.dedup();
        assert_eq!(words.len(), 5);
    }
}
