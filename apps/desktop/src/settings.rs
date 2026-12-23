//! Die Einstellungen (#11742): links die Bereiche, rechts je Bereich eine
//! Seite mit Überschrift, Gruppen und kurzen Erklärungen.
//!
//! Was für ein Konto gilt, steht auf der Seite dieses Kontos. Was für das
//! Programm auf diesem Gerät gilt — Darstellung, Lesen, Benachrichtigungen —,
//! hat je eine eigene Seite. Vorher stand beides untereinander in einer
//! schmalen Spalte neben dem Kontoformular, und man musste suchen, ob eine
//! Einstellung zum Konto gehört oder zum Gerät.
//!
//! Die Einstellungen ersetzen beim Öffnen das ganze Fenster: Die
//! Ordnerleiste daneben war eine zweite Navigation, die mit dieser hier nichts
//! zu tun hatte. Zurück geht es oben links, wo sonst „Neue E-Mail“ steht.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AuthMethod, Health, MailProtocol, TlsMode};

use crate::{ColorMode, ColorScheme, Form, Mailbox, Settings, Symbol, mail_font, quiet};

/// Welche Seite rechts steht. Ein Konto ist kein eigener Bereich, sondern
/// `Account` mit der `account_id` der Einstellungen — `None` heisst: neues Konto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Section {
    #[default]
    Account,
    Appearance,
    Reading,
    Notifications,
    /// Der Postfachassistent (`assistant_settings.rs`).
    Assistant,
}

impl Section {
    /// Die Bereiche, die für das ganze Programm gelten, in der Reihenfolge
    /// der Navigation.
    const GENERAL: [(Section, Symbol, &'static str); 4] = [
        (Section::Appearance, Symbol::Palette, "Darstellung"),
        (Section::Reading, Symbol::BookOpen, "Lesen"),
        (Section::Notifications, Symbol::Bell, "Benachrichtigungen"),
        (Section::Assistant, Symbol::Sparkles, "Assistent"),
    ];
}

/// Wie es einem Konto geht, in Worten und als Ton für den Punkt davor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Good,
    Warning,
    Error,
    Quiet,
}

fn account_state(health: &Health) -> (&'static str, Tone) {
    match health {
        Health::Good => ("Verbunden", Tone::Good),
        Health::Degraded { .. } => ("Verbindung wacklig", Tone::Warning),
        Health::Broken { .. } => ("Gestört", Tone::Error),
        Health::LoginRequired { .. } => ("Anmeldung nötig", Tone::Error),
        Health::Unknown => ("Noch nicht geprüft", Tone::Quiet),
    }
}

/// Kopf einer Seite: Titel, darunter ein Satz, worum es geht.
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

/// Eine Gruppe auf einer Seite: Überschrift, auf Wunsch eine Erklärung,
/// darunter die Bedienelemente. Gruppen trennt eine Linie.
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

/// Ein Eingabefeld mit Beschriftung darüber.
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
        .child(Input::new(status).small())
}

/// Beschriftung über einer Auswahl, wie bei einem Feld.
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

/// Der farbige Punkt vor einem Kontozustand.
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
    /// Eine Seite wählen. Ein Klick auf das Konto, dessen Formular schon
    /// offen ist (oder auf „Konto hinzufügen“, während das neue offen ist),
    /// lädt nicht neu — sonst wäre eine halb getippte Änderung weg, nur weil
    /// man kurz bei der Darstellung nachgesehen hat.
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

    /// Eine Auswahl aus wenigen festen Möglichkeiten als Knopfreihe —
    /// gewählt ist primär, der Rest umrandet, wie bei der Signatur.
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
                            // Je Seite eine eigene Kennung: Eine andere Seite
                            // beginnt oben, nicht bei der Scrollhöhe der vorigen.
                            .id(SharedString::from(format!(
                                "einstellungen-seite-{:?}-{}",
                                settings.section,
                                settings.account_id.as_deref().unwrap_or("neu")
                            )))
                            .flex_1()
                            .overflow_y_scroll()
                            .child(div().px_8().pt_6().pb_4().max_w(px(640.0)).child(page)),
                    )
                    .children(bar),
            )
            .into_any_element()
    }

    /// Links: zurück zur Post, die Konten, die allgemeinen Bereiche. Sieht aus
    /// wie die Ordnerleiste, damit man sich nicht umgewöhnen muss.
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

        let mut accounts = v_flex().gap_px().child(group_header("Konten", cx));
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
                ElementId::from("konto-neu"),
                Symbol::Plus,
                "Konto hinzufügen".to_owned(),
                0,
                to_account && settings.account_id.is_none(),
                cx,
            )
            .on_click(
                cx.listener(|this, _, window, cx| this.show_account_settings(None, window, cx)),
            ),
        );

        let mut general = v_flex().gap_px().child(group_header("Allgemein", cx));
        for (section, symbol, name) in Section::GENERAL {
            general = general.child(
                self.page_row(
                    ElementId::from(SharedString::from(format!("bereich-{name}"))),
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
                    Button::new("zur-post")
                        .outline()
                        .w_full()
                        .icon(Symbol::ArrowLeft)
                        .label("Zurück zur Post")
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

    /// Ein Konto: Absender, Server, Signatur, Entfernen. Speichern und
    /// Prüfen stehen in einer Leiste unter der Seite, damit sie nicht erst
    /// nach dem Scrollen auftauchen.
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

        // Kopf: Name des Kontos, darunter Adresse und Zustand.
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
                if new { "Konto hinzufügen" } else { "Konto" },
                subline(
                    if new {
                        "Ein Postfach auf diesem Gerät einrichten."
                    } else {
                        "Wird geladen …"
                    },
                    cx,
                ),
                cx,
            ),
        };

        let protocol_choice = self.choice(
            "protokoll",
            &[
                (MailProtocol::Imap, "IMAP + SMTP"),
                (MailProtocol::Jmap, "JMAP"),
            ],
            settings.protocol,
            cx,
            |this, protocol, window, cx| this.choose_protocol(protocol, window, cx),
        );
        let tls_choice = self.choice(
            "verschluesselung",
            &[(TlsMode::Tls, "TLS"), (TlsMode::Starttls, "STARTTLS")],
            settings.tls_mode,
            cx,
            |this, tls_mode, window, cx| this.choose_tls_mode(tls_mode, window, cx),
        );

        let mut page = v_flex().child(header);
        if let Some(block) = browser_block {
            page = page.child(
                group(
                    if new {
                        "Im Browser anmelden"
                    } else {
                        "Anmeldung"
                    },
                    (!new).then_some(
                        "Server und Zugang legt der Anbieter fest; ein Passwort gibt es für \
                         dieses Konto nicht.",
                    ),
                    cx,
                )
                .child(block),
            );
        }

        page = page.child(
            group("Absender", Some("So erscheinst du bei den Empfängern."), cx)
                .child(field(
                    "Absendername (steht im „Von“)",
                    &fields.sender_name,
                    cx,
                ))
                .child(field("E-Mail-Adresse", &fields.address, cx))
                .child(field(
                    "Bezeichnung (nur für dich, in der Seitenleiste)",
                    &fields.label,
                    cx,
                )),
        );

        // Bei einem im Browser angemeldeten Konto gehören Server und Zugang
        // dem Anbieter; hier gäbe es nur etwas kaputtzumachen.
        if settings.provider.is_none() {
            let mut server = group(
                "Server und Anmeldung",
                Some(if jmap {
                    "Verschlüsselung: HTTPS. Ohne Verschlüsselung meldet sich RustyMail nirgends an."
                } else {
                    "Ohne Verschlüsselung meldet sich RustyMail nirgends an."
                }),
                cx,
            )
            .child(labelled("Protokoll", protocol_choice, cx))
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(field(
                        if jmap { "JMAP-Server" } else { "IMAP-Server" },
                        &fields.host,
                        cx,
                    ))
                    .child(div().w(px(150.0)).flex_shrink_0().child(field(
                        format!("Port (leer = {})", Form::default_port(settings.protocol)),
                        &fields.port,
                        cx,
                    ))),
            )
            .when(!jmap, |server| {
                server.child(labelled("Verschlüsselung beim Lesen", tls_choice, cx))
            })
            .when(jmap, |server| {
                server.child(field(
                    "Sitzungsadresse (leer = https://Server)",
                    &fields.jmap_session,
                    cx,
                ))
            })
            .child(field("Benutzername (leer = Adresse)", &fields.username, cx))
            .child(field(
                if new {
                    "Passwort"
                } else {
                    "Neues Passwort (leer = unverändert)"
                },
                &fields.password,
                cx,
            ));
            if settings.auth_method == AuthMethod::XOauth2 {
                server = server.child(quiet(
                    "Dieses Konto meldet sich mit XOAUTH2 an. Das Passwortfeld nimmt dann ein \
                     Zugriffstoken.",
                    cx,
                ));
            }
            page = page.child(server);

            if !jmap {
                page = page.child(
                    group(
                        "Postausgang (SMTP)",
                        Some("465 mit TLS, 587 mit STARTTLS."),
                        cx,
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_end()
                            .child(field(
                                "SMTP-Server (leer = wie IMAP)",
                                &fields.smtp_host,
                                cx,
                            ))
                            .child(div().w(px(150.0)).flex_shrink_0().child(field(
                                "Port (leer = 465)",
                                &fields.smtp_port,
                                cx,
                            ))),
                    ),
                );
            }
        }

        page = page.child(group("Schreiben und Signatur", None, cx).child(signature_block));

        // Entfernen, mit Rückfrage
        if let Some(account_id) = settings.account_id.clone() {
            let mut danger = group(
                "Konto entfernen",
                Some(
                    "Löscht die Kopie auf diesem Rechner und das gespeicherte Passwort. Das \
                     Postfach auf dem Server bleibt, wie es ist.",
                ),
                cx,
            );
            if settings.remove_question {
                danger = danger
                    .child(div().text_sm().child("Wirklich entfernen?"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("entfernen-ja")
                                    .danger()
                                    .small()
                                    .label("Ja, entfernen")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.remove(account_id.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("entfernen-nein")
                                    .ghost()
                                    .small()
                                    .label("Abbrechen")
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
                        Button::new("entfernen")
                            .danger()
                            .small()
                            .label("Konto entfernen …")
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

        // Die Leiste unten: Speichern, Prüfen, und was dabei herauskam.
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
                        "Anmeldung klappt."
                    } else {
                        "Anmeldung klappt — Posteingang und Postausgang."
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
                Button::new("einst-speichern")
                    .primary()
                    .small()
                    .loading(settings.running)
                    .disabled(blocked)
                    .label(if new { "Konto anlegen" } else { "Speichern" })
                    .on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx))),
            )
            .child(
                Button::new("einst-pruefen")
                    .outline()
                    .small()
                    .loading(settings.check_running)
                    .disabled(blocked || settings.check_running)
                    .label("Verbindung prüfen")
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
        let light_dark = self.choice(
            "darstellung",
            &ColorMode::ALL,
            self.color_mode,
            cx,
            |this, mode, window, cx| this.choose_color_mode(mode, window, cx),
        );
        let color_scheme = self.choice(
            "farbschema",
            &ColorScheme::ALL,
            self.color_scheme,
            cx,
            |this, schema, window, cx| this.choose_color_scheme(schema, window, cx),
        );
        let family = self.choice(
            "mailschrift",
            &[
                (mail_html::GenericFamily::SansSerif, "Serifenlos"),
                (mail_html::GenericFamily::Serif, "Mit Serifen"),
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
                    "Das System zeigt gerade: dunkel"
                } else {
                    "Das System zeigt gerade: hell"
                },
                cx,
            )
        });

        v_flex()
            .child(page_header(
                "Darstellung",
                subline(
                    "Gilt für alle Konten auf diesem Gerät und wirkt sofort.",
                    cx,
                ),
                cx,
            ))
            .child(
                group("Hell oder dunkel", None, cx)
                    .child(h_flex().child(light_dark))
                    .children(system),
            )
            .child(group("Farbschema", None, cx).child(h_flex().child(color_scheme)))
            .child(
                group(
                    "Schrift in Mails",
                    Some("Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos."),
                    cx,
                )
                .child(h_flex().child(family))
                .when_some(self.font_choice.as_ref(), |group, (selection, _)| {
                    group.child(labelled(
                        "Bestimmte Schrift",
                        div().w(px(280.0)).child(
                            Select::new(selection)
                                .small()
                                .placeholder(mail_font::SYSTEM_DEFAULT)
                                .menu_width(px(320.0))
                                .search_placeholder("Schrift suchen"),
                        ),
                        cx,
                    ))
                }),
            )
            .into_any_element()
    }

    fn page_reading(&self, cx: &mut Context<Self>) -> AnyElement {
        let order = self.choice(
            "time-order",
            &crate::timeline::TimeOrder::ALL,
            self.time_order,
            cx,
            |this, order, _window, cx| this.time_order_choose(order, cx),
        );
        v_flex()
            .child(page_header(
                "Lesen",
                subline("Gilt für alle Konten auf diesem Gerät.", cx),
                cx,
            ))
            .child(
                group(
                    "Reihenfolge im Gespräch",
                    Some("Wo die neueste Nachricht steht: unten, wie in einem Chat, oder oben."),
                    cx,
                )
                .child(h_flex().child(order)),
            )
            .child(
                group(
                    "Bilder automatisch laden",
                    Some("Bilder aus dem Netz lädt RustyMail nur von diesen Absendern ohne Nachfrage."),
                    cx,
                )
                .child(self.show_remote_content_permissions(cx)),
            )
            .into_any_element()
    }

    fn page_notifications(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .child(page_header(
                "Benachrichtigungen",
                subline("Gilt für dieses Gerät.", cx),
                cx,
            ))
            .child(
                group(
                    "Neue Post",
                    Some(
                        "Wenn das Fenster nicht vorn ist: Absender und Betreff neuer Mails im \
                         Eingang.",
                    ),
                    cx,
                )
                .child(
                    h_flex().child(
                        Switch::new("benachrichtigungen")
                            .checked(self.notifications.on)
                            .label("Bei neuer Post benachrichtigen")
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
    // Nicht `super::*`: Das holt `gpui_kit::*` herein, und dessen `test`
    // überdeckt `#[test]` (#7313).
    use super::{Tone, account_state};
    use mail_core::Health;

    /// Jeder Zustand hat ein eigenes Wort, und alles, was den Abgleich
    /// anhält, ist rot — das Warnzeichen in der Navigation hängt daran.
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
