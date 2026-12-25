//! The settings page "Assistent" (#11762): where the mailbox assistant gets
//! its suggestions, and for which accounts it may read mails.
//!
//! What is stored is the core's business (`mail_core::assistant`); here is
//! only what the page currently shows. The API key goes into the keyring on
//! save and is gone for the UI after that: it only asks the core *whether*
//! one is stored.
//!
//! Each source says where the mail text goes (Bastian, 22.12.2026:
//! "für manche ist es ja auch ein datenschutzrelevantes Thema"). Only that —
//! no statements about retention or training that nobody here can back up.
//!
//! "Claude (Abo)" (#11753) runs the installed `claude`; the page shows
//! whether it is found and logged in. More sources (Codex #11751,
//! OpenAI-compatible #11754) come as further variants of [`SourceChoice`].

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantSource, SubscriptionDetection, SubscriptionLogin};

use crate::settings::{group, labelled, page_header, subline};
use crate::text_field::text_field;
use crate::{Mailbox, Symbol, quiet, timestamp_long};

/// Where Ollama usually listens.
pub(crate) const OLLAMA_DEFAULT: &str = "http://127.0.0.1:11434";

/// Anthropic's models to choose from; the first one is the default
/// (Bastian, 22.12.2026: "Sonnet 5.5").
pub(crate) const CLAUDE_MODELS: [(&str, &str); 3] = [
    // i18n: keep-start — product names
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
    // i18n: keep-end
];

/// The button row "Quelle". Unlike [`AssistantSource`], without details:
/// Ollama can be chosen before a model is settled and stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceChoice {
    Off,
    Claude,
    ClaudeSubscription,
    Ollama,
}

impl SourceChoice {
    pub(crate) fn all() -> [(SourceChoice, &'static str); 4] {
        [
            (SourceChoice::Off, mail_texts::off()),
            (SourceChoice::Claude, mail_texts::claude_api_key()),
            (
                SourceChoice::ClaudeSubscription,
                mail_texts::claude_subscription_choice(),
            ),
            (SourceChoice::Ollama, "Ollama"), // i18n: keep — a product name
        ]
    }

    pub(crate) fn for_source(source: &AssistantSource) -> Self {
        match source {
            AssistantSource::Off => Self::Off,
            AssistantSource::Anthropic { .. } => Self::Claude,
            AssistantSource::ClaudeSubscription { .. } => Self::ClaudeSubscription,
            AssistantSource::Ollama { .. } => Self::Ollama,
        }
    }
}

/// Is the address on this machine? Only what is certain without a lookup:
/// `localhost`, 127.0.0.0/8 and `::1` (the core does the same). A name that
/// happens to point here does not count — better "geht an" once too often.
pub(crate) fn on_this_machine(address: &str) -> bool {
    match url::Url::parse(address.trim())
        .ok()
        .and_then(|url| url.host().map(|host| host.to_owned()))
    {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// The sentence at the consent: where the text of the mails goes. Factual,
/// without promises about what happens to it there.
pub(crate) fn target_sentence(source: &AssistantSource) -> Option<String> {
    match source {
        AssistantSource::Off => None,
        AssistantSource::Anthropic { .. } => {
            Some(mail_texts::assistant_target_anthropic().to_owned())
        }
        AssistantSource::ClaudeSubscription { .. } => {
            Some(mail_texts::assistant_target_subscription().to_owned())
        }
        AssistantSource::Ollama { address, .. } if on_this_machine(address) => {
            Some(mail_texts::assistant_target_ollama_here(address))
        }
        AssistantSource::Ollama { address, .. } => {
            Some(mail_texts::assistant_target_ollama_remote(address))
        }
    }
}

/// Who wrote the suggestion, for the label above a summary
/// (`assistant.rs`).
pub(crate) fn origin(source: &AssistantSource) -> Option<String> {
    match source {
        AssistantSource::Off => None,
        AssistantSource::Anthropic { .. } => Some(mail_texts::origin_claude().into()),
        AssistantSource::ClaudeSubscription { .. } => {
            Some(mail_texts::origin_claude_subscription().into())
        }
        AssistantSource::Ollama { model, .. } => Some(mail_texts::origin_ollama(model)),
    }
}

/// What is shown at the bottom after a source is saved.
pub(crate) fn stored_sentence(source: &AssistantSource, reset: bool) -> String {
    let mut sentence = match target_sentence(source) {
        None => mail_texts::assistant_is_off().to_owned(),
        Some(target) => mail_texts::saved_sentence(target),
    };
    if reset {
        sentence.push(' ');
        sentence.push_str(mail_texts::accounts_switched_off_again());
    }
    sentence
}

/// The model buttons for Claude: the known ones, plus a differently stored
/// model with its own name, so that it is not chosen invisibly.
pub(crate) fn claude_models(stored: Option<&str>) -> Vec<(String, String)> {
    let mut models: Vec<(String, String)> = CLAUDE_MODELS
        .iter()
        .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
        .collect();
    if let Some(own_model) = stored.filter(|model| !models.iter().any(|(id, _)| id == model)) {
        models.push((own_model.to_owned(), own_model.to_owned()));
    }
    models
}

/// What is shown at the bottom after an action on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Feedback {
    Good(String),
    Error(String),
}

/// The state of the page and, for the reading view, what the core last
/// said about the source and the consents.
pub(crate) struct AssistantSettings {
    /// What the core has stored.
    pub(crate) source: AssistantSource,
    /// What the button row shows. Differs only while Ollama is chosen but no
    /// model is stored yet.
    pub(crate) choice: SourceChoice,
    /// `None`: not asked yet.
    pub(crate) key_present: Option<bool>,
    /// "Ändern" pressed: the field is shown again.
    change_key: bool,
    key_field: Entity<InputState>,
    address_field: Entity<InputState>,
    /// The core's hint about the address (unencrypted on the network), or
    /// why it is not an address.
    address: Result<Option<String>, String>,
    /// The models of the Ollama at the address; `None`: not asked yet.
    models: Option<Result<Vec<String>, String>>,
    /// The address that `models` applies to.
    models_for: String,
    load_models: bool,
    /// Claude (Abo): own path to the program, empty = search.
    subscription_path_field: Entity<InputState>,
    /// Claude (Abo): own model, empty = the program's default model.
    subscription_model_field: Entity<InputState>,
    /// Where `claude` is and whether it is logged in; `None`: not asked yet.
    subscription_detection: Option<SubscriptionDetection>,
    check_subscription: bool,
    /// Per account: since when it has consented (`None`: not).
    pub(crate) consents: HashMap<String, Option<i64>>,
    running: bool,
    feedback: Option<Feedback>,
    _address_subscription: Subscription,
}

impl AssistantSettings {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Mailbox>) -> Self {
        let key_field = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("sk-ant-…") // i18n: keep — the key's format
        });
        let address_field = cx.new(|cx| InputState::new(window, cx).default_value(OLLAMA_DEFAULT));
        let subscription_path_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mail_texts::auto_search_placeholder())
        });
        let subscription_model_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mail_texts::claude_default_model_placeholder())
        });
        let subscription = cx.subscribe_in(
            &address_field,
            window,
            |this, _field, event, window, cx| match event {
                InputEvent::Change => this.assistant_address_changed(cx),
                InputEvent::PressEnter { .. } => this.assistant_fetch_models(window, cx),
                _ => {}
            },
        );
        Self {
            source: AssistantSource::Off,
            choice: SourceChoice::Off,
            key_present: None,
            change_key: false,
            key_field,
            address_field,
            address: Ok(None),
            models: None,
            models_for: String::new(),
            load_models: false,
            subscription_path_field,
            subscription_model_field,
            subscription_detection: None,
            check_subscription: false,
            consents: HashMap::new(),
            running: false,
            feedback: None,
            _address_subscription: subscription,
        }
    }

    /// Is the assistant allowed for this account?
    pub(crate) fn consented(&self, account_id: &str) -> bool {
        matches!(self.consents.get(account_id), Some(Some(_)))
    }

    /// For how many accounts the assistant is switched on.
    pub(crate) fn allowed(&self) -> usize {
        self.consents
            .values()
            .filter(|since| since.is_some())
            .count()
    }
}

impl Mailbox {
    /// The page is shown: read everything again, and if Ollama is chosen,
    /// fetch its models to choose from right away (`/api/tags`, loads nothing).
    pub(crate) fn open_assistant_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant.feedback = None;
        self.assistant.models = None;
        self.assistant.models_for.clear();
        self.assistant_load_and(true, window, cx);
    }

    /// Reads the source, whether a key is there, and the consents of all
    /// accounts. After the accounts are loaded (for the button "Zusammenfassen")
    /// and when the page opens.
    pub(crate) fn assistant_load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant_load_and(false, window, cx);
    }

    fn assistant_load_and(
        &mut self,
        fetch_models: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let accounts: Vec<String> = self
            .accounts
            .iter()
            .map(|account| account.id.clone())
            .collect();
        self.in_core(
            window,
            cx,
            async move {
                let source = core.assistant_setting();
                let key = core.assistant_has_key();
                let consents: Vec<_> = accounts
                    .into_iter()
                    .map(|id| {
                        let state = core.assistant_consent(id.clone());
                        (id, state)
                    })
                    .collect();
                (source, key, consents)
            },
            move |this, (source, key, consents), window, cx| {
                let page = &mut this.assistant;
                match source {
                    Ok(source) => {
                        let ollama = matches!(source, AssistantSource::Ollama { .. });
                        let subscription =
                            matches!(source, AssistantSource::ClaudeSubscription { .. });
                        this.assistant_adopt_source(source, window, cx);
                        if fetch_models && ollama {
                            this.assistant_fetch_models(window, cx);
                        }
                        if fetch_models && subscription {
                            this.assistant_detect_subscription(window, cx);
                        }
                    }
                    Err(error) => page.feedback = Some(Feedback::Error(error.to_string())),
                }
                let page = &mut this.assistant;
                match key {
                    Ok(existing) => page.key_present = Some(existing),
                    Err(error) => page.feedback = Some(Feedback::Error(error.to_string())),
                }
                for (id, state) in consents {
                    match state {
                        Ok(since) => {
                            page.consents.insert(id, since);
                        }
                        Err(error) => page.feedback = Some(Feedback::Error(error.to_string())),
                    }
                }
            },
        );
    }

    /// What the core has stored, onto the page: the choice, and for Ollama
    /// the address into the field.
    fn assistant_adopt_source(
        &mut self,
        source: AssistantSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = &mut self.assistant;
        page.choice = SourceChoice::for_source(&source);
        if let AssistantSource::Ollama { address, .. } = &source
            && page.address_field.read(cx).value().trim() != address
        {
            let address = address.clone();
            page.address_field
                .update(cx, |field, cx| field.set_value(address, window, cx));
        }
        if let AssistantSource::ClaudeSubscription { path, model } = &source {
            for (field, value) in [
                (
                    page.subscription_path_field.clone(),
                    path.clone().unwrap_or_default(),
                ),
                (
                    page.subscription_model_field.clone(),
                    model.clone().unwrap_or_default(),
                ),
            ] {
                if field.read(cx).value().trim() != value {
                    field.update(cx, |field, cx| field.set_value(value, window, cx));
                }
            }
        }
        self.assistant.source = source;
        self.assistant_address_changed(cx);
    }

    /// Claude (Abo) as it stands in the fields.
    fn assistant_subscription_from_fields(&self, cx: &App) -> AssistantSource {
        let value = |field: &Entity<InputState>| {
            Some(field.read(cx).value().trim().to_owned()).filter(|value| !value.is_empty())
        };
        AssistantSource::ClaudeSubscription {
            path: value(&self.assistant.subscription_path_field),
            model: value(&self.assistant.subscription_model_field),
        }
    }

    /// Looks for `claude` (own path from the field, otherwise the fixed places
    /// and then `PATH`) and asks whether it is logged in. Reads no mail.
    fn assistant_detect_subscription(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let path = Some(
            self.assistant
                .subscription_path_field
                .read(cx)
                .value()
                .trim()
                .to_owned(),
        )
        .filter(|path| !path.is_empty());
        self.assistant.check_subscription = true;
        self.in_core(
            window,
            cx,
            async move { core.assistant_detect_subscription(path).await },
            |this, detection, _window, _cx| {
                this.assistant.check_subscription = false;
                this.assistant.subscription_detection = Some(detection);
            },
        );
        cx.notify();
    }

    /// Saves path and model from the fields and checks again.
    fn assistant_save_subscription(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.assistant_subscription_from_fields(cx);
        self.assistant_configure(source, window, cx);
        self.assistant_detect_subscription(window, cx);
    }

    /// Checks the address in the field while typing: a hint for `http://` into
    /// the network, an error for something that is not an address. The model
    /// list no longer applies then.
    fn assistant_address_changed(&mut self, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let address = self
            .assistant
            .address_field
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let page = &mut self.assistant;
        page.address = core
            .assistant_check_ollama(address.clone())
            .map(|detail| detail.hint)
            .map_err(|error| error.to_string());
        if address != page.models_for {
            page.models = None;
        }
        cx.notify();
    }

    fn assistant_choose_source(
        &mut self,
        choice: SourceChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.assistant.choice = choice;
        self.assistant.feedback = None;
        match choice {
            SourceChoice::Off => self.assistant_configure(AssistantSource::Off, window, cx),
            SourceChoice::Claude => {
                let model = match &self.assistant.source {
                    AssistantSource::Anthropic { model } => model.clone(),
                    _ => CLAUDE_MODELS[0].0.to_owned(),
                };
                self.assistant_configure(AssistantSource::Anthropic { model }, window, cx)
            }
            SourceChoice::ClaudeSubscription => {
                let source = self.assistant_subscription_from_fields(cx);
                self.assistant_configure(source, window, cx);
                self.assistant_detect_subscription(window, cx);
            }
            // Saved only once there is a model; fetch the list first.
            SourceChoice::Ollama => {
                if !matches!(self.assistant.source, AssistantSource::Ollama { .. }) {
                    self.assistant_fetch_models(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Saves the source. If the target of the mails changes with it, the core
    /// withdraws the consent of all accounts; that is why they are read again
    /// afterwards.
    fn assistant_configure(
        &mut self,
        source: AssistantSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let accounts: Vec<String> = self
            .accounts
            .iter()
            .map(|account| account.id.clone())
            .collect();
        let before = self.assistant.allowed();
        self.assistant.running = true;
        self.in_core(
            window,
            cx,
            async move {
                let result = core.assistant_configure(source);
                let consents: Vec<_> = accounts
                    .into_iter()
                    .map(|id| {
                        let state = core.assistant_consent(id.clone());
                        (id, state)
                    })
                    .collect();
                (result, consents)
            },
            move |this, (result, consents), window, cx| {
                this.assistant.running = false;
                for (id, state) in consents {
                    if let Ok(since) = state {
                        this.assistant.consents.insert(id, since);
                    }
                }
                match result {
                    Ok(source) => {
                        let reset = before > 0 && this.assistant.allowed() == 0;
                        this.assistant.feedback =
                            Some(Feedback::Good(stored_sentence(&source, reset)));
                        this.assistant_adopt_source(source, window, cx);
                    }
                    Err(error) => {
                        this.assistant.choice = SourceChoice::for_source(&this.assistant.source);
                        this.assistant.feedback = Some(Feedback::Error(error.to_string()));
                    }
                }
            },
        );
    }

    /// Asks the Ollama at the address in the field for its models
    /// (`/api/tags`). Loads no model.
    fn assistant_fetch_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if self.assistant.address.is_err() {
            return;
        }
        let address = self
            .assistant
            .address_field
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.assistant.load_models = true;
        self.assistant.models_for = address.clone();
        self.in_core(
            window,
            cx,
            async move { core.assistant_ollama_models(address).await },
            |this, result, _window, _cx| {
                let page = &mut this.assistant;
                page.load_models = false;
                page.models = Some(result.map_err(|error| error.to_string()));
            },
        );
        cx.notify();
    }

    fn assistant_save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let key = self.assistant.key_field.read(cx).value().to_string();
        // The field is emptied right away, not only after saving: the key
        // should not stay in the window a moment longer than needed.
        self.assistant
            .key_field
            .update(cx, |field, cx| field.set_value("", window, cx));
        if key.trim().is_empty() {
            return;
        }
        self.assistant.running = true;
        self.in_core(
            window,
            cx,
            async move { core.assistant_set_key(key) },
            |this, result, _window, _cx| {
                let page = &mut this.assistant;
                page.running = false;
                match result {
                    Ok(()) => {
                        page.key_present = Some(true);
                        page.change_key = false;
                        page.feedback = Some(Feedback::Good(mail_texts::api_key_saved().into()));
                    }
                    Err(error) => page.feedback = Some(Feedback::Error(error.to_string())),
                }
            },
        );
        cx.notify();
    }

    fn assistant_remove_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.assistant.running = true;
        self.in_core(
            window,
            cx,
            async move { core.assistant_delete_key() },
            |this, result, _window, _cx| {
                let page = &mut this.assistant;
                page.running = false;
                match result {
                    Ok(()) => {
                        page.key_present = Some(false);
                        page.change_key = false;
                        page.feedback = Some(Feedback::Good(mail_texts::api_key_removed().into()));
                    }
                    Err(error) => page.feedback = Some(Feedback::Error(error.to_string())),
                }
            },
        );
        cx.notify();
    }

    fn assistant_consent(
        &mut self,
        account_id: String,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move {
                let state = core.assistant_grant_consent(account_id.clone(), yes);
                (account_id, state)
            },
            |this, (account_id, state), _window, _cx| match state {
                Ok(since) => {
                    this.assistant.consents.insert(account_id, since);
                    // That settles "Schalte sie neu ein".
                    this.assistant.feedback = None;
                }
                Err(error) => this.assistant.feedback = Some(Feedback::Error(error.to_string())),
            },
        );
    }

    /// A row of buttons for options that are only known at run time
    /// (models). Like [`Mailbox::choice`], only with text.
    fn assistant_button_row(
        &self,
        id: &'static str,
        options: Vec<(String, String)>,
        current: Option<&str>,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Mailbox, String, &mut Window, &mut Context<Mailbox>) + 'static,
    ) -> Div {
        let choose = std::rc::Rc::new(choose);
        h_flex()
            .gap_1()
            .flex_wrap()
            .children(
                options
                    .into_iter()
                    .enumerate()
                    .map(|(index, (value, label))| {
                        let chosen = current == Some(value.as_str());
                        let choose = choose.clone();
                        Button::new((id, index))
                            .small()
                            .disabled(self.assistant.running)
                            .when(chosen, |button| button.primary())
                            .when(!chosen, |button| button.outline())
                            .label(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                choose(this, value.clone(), window, cx)
                            }))
                    }),
            )
    }

    pub(crate) fn page_assistant(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.assistant;
        let source_choice = self.choice(
            "assistent-quelle",
            &SourceChoice::all(),
            page.choice,
            cx,
            |this, choice, window, cx| this.assistant_choose_source(choice, window, cx),
        );

        let mut content = v_flex()
            .child(page_header(
                mail_texts::assistant(),
                subline(mail_texts::assistant_page_hint(), cx),
                cx,
            ))
            .child(
                group(
                    mail_texts::source(),
                    Some(mail_texts::source_explained()),
                    cx,
                )
                .child(h_flex().child(source_choice))
                .when(page.allowed() > 0, |group| {
                    group.child(quiet(mail_texts::switch_target_warning(), cx))
                }),
            );

        content = match page.choice {
            SourceChoice::Off => content,
            SourceChoice::Claude => content.child(self.assistant_claude(cx)),
            SourceChoice::ClaudeSubscription => {
                content.child(self.assistant_claude_subscription(cx))
            }
            SourceChoice::Ollama => content.child(self.assistant_ollama(cx)),
        };

        content = content.child(self.assistant_accounts(cx));

        let theme = cx.theme();
        content
            .when_some(page.feedback.clone(), |content, feedback| {
                let (symbol, color, text) = match feedback {
                    Feedback::Good(text) => (Symbol::CircleCheck, theme.success, text),
                    Feedback::Error(text) => (Symbol::CircleX, theme.danger, text),
                };
                content.child(
                    h_flex()
                        .id("assistent-rueckmeldung")
                        .gap_1p5()
                        .items_start()
                        .pt_3()
                        .text_sm()
                        .text_color(color)
                        .child(Icon::new(symbol).small())
                        .child(div().flex_1().min_w_0().whitespace_normal().child(text)),
                )
            })
            .into_any_element()
    }

    fn assistant_claude(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.assistant;
        let model = match &page.source {
            AssistantSource::Anthropic { model } => Some(model.as_str()),
            _ => None,
        };
        let model_choice = self.assistant_button_row(
            "assistent-claude-modell",
            claude_models(model),
            model,
            cx,
            |this, model, window, cx| {
                this.assistant_configure(AssistantSource::Anthropic { model }, window, cx)
            },
        );

        let key: AnyElement =
            match (page.key_present, page.change_key) {
                (Some(true), false) => h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .text_sm()
                            .text_color(cx.theme().success)
                            .child(Icon::new(Symbol::CircleCheck).small())
                            .child(mail_texts::saved()),
                    )
                    .child(
                        Button::new("assistent-schluessel-aendern") // i18n: keep — element id
                            .outline()
                            .small()
                            .disabled(page.running)
                            .label(mail_texts::change())
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.assistant.change_key = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("assistent-schluessel-entfernen") // i18n: keep — element id
                            .danger()
                            .small()
                            .disabled(page.running)
                            .label(mail_texts::remove())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.assistant_remove_key(window, cx)
                            })),
                    )
                    .into_any_element(),
                _ => h_flex()
                    .gap_2()
                    .items_end()
                    .child(
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if page.change_key {
                                        mail_texts::new_api_key()
                                    } else {
                                        mail_texts::api_key()
                                    }),
                            )
                            .child(text_field(
                                &page.key_field,
                                Input::new(&page.key_field).small(),
                            )),
                    )
                    .child(
                        Button::new("assistent-schluessel-speichern") // i18n: keep — element id
                            .primary()
                            .small()
                            .loading(page.running)
                            .disabled(page.running)
                            .label(mail_texts::save())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.assistant_save_key(window, cx)
                            })),
                    )
                    .when(page.change_key, |strip| {
                        strip.child(
                            Button::new("assistent-schluessel-abbrechen") // i18n: keep — element id
                                .ghost()
                                .small()
                                .label(mail_texts::cancel())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.assistant.change_key = false;
                                    this.assistant
                                        .key_field
                                        .update(cx, |field, cx| field.set_value("", window, cx));
                                    cx.notify();
                                })),
                        )
                    })
                    .into_any_element(),
            };

        group(
            "Claude", // i18n: keep — product name
            Some(mail_texts::claude_api_key_hint()),
            cx,
        )
        .child(key)
        .child(labelled(mail_texts::model(), model_choice, cx))
    }

    /// Claude (Abo): whether `claude` is found (with its path), whether it is
    /// logged in, own path and own model.
    fn assistant_claude_subscription(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.assistant;
        let theme = cx.theme();
        let row = |symbol: Symbol, color: Hsla, text: String| {
            h_flex()
                .gap_1p5()
                .items_start()
                .text_sm()
                .text_color(color)
                .child(Icon::new(symbol).small())
                .child(div().flex_1().min_w_0().whitespace_normal().child(text))
        };
        let state: AnyElement = match &page.subscription_detection {
            _ if page.check_subscription => {
                quiet(mail_texts::searching_claude(), cx).into_any_element()
            }
            None => quiet(mail_texts::not_checked_yet_sentence(), cx).into_any_element(),
            Some(SubscriptionDetection { path: None, .. }) => v_flex()
                .gap_1()
                .child(row(
                    Symbol::CircleX,
                    theme.danger,
                    mail_texts::claude_not_found().into(),
                ))
                .child(quiet(mail_texts::claude_search_paths(), cx))
                .into_any_element(),
            Some(SubscriptionDetection {
                path: Some(path),
                login,
            }) => {
                let login = match login {
                    SubscriptionLogin::LoginResult { subscription } => row(
                        Symbol::CircleCheck,
                        theme.success,
                        match subscription {
                            Some(subscription) => mail_texts::logged_in_subscription(subscription),
                            None => mail_texts::logged_in().into(),
                        },
                    ),
                    SubscriptionLogin::NotLoggedIn => row(
                        Symbol::CircleX,
                        theme.danger,
                        mail_texts::claude_not_logged_in().into(),
                    ),
                    SubscriptionLogin::Unknown => row(
                        Symbol::Info,
                        theme.warning,
                        mail_texts::claude_login_unknown().into(),
                    ),
                };
                v_flex()
                    .gap_1()
                    .child(row(
                        Symbol::CircleCheck,
                        theme.success,
                        mail_texts::found_at(path),
                    ))
                    .child(login)
                    .into_any_element()
            }
        };
        let field = |title: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(title),
                )
                .child(text_field(input, Input::new(input).small()))
        };

        group(
            mail_texts::claude_subscription_choice(),
            Some(mail_texts::claude_subscription_hint()),
            cx,
        )
        .child(state)
        .child(field(
            mail_texts::own_claude_path(),
            &page.subscription_path_field,
        ))
        .child(field(
            mail_texts::model_example_field(),
            &page.subscription_model_field,
        ))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("assistent-abo-speichern") // i18n: keep — element id
                        .primary()
                        .small()
                        .loading(page.running)
                        .disabled(page.running)
                        .label(mail_texts::save())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.assistant_save_subscription(window, cx)
                        })),
                )
                .child(
                    Button::new("assistent-abo-pruefen") // i18n: keep — element id
                        .outline()
                        .small()
                        .loading(page.check_subscription)
                        .disabled(page.check_subscription)
                        .label(mail_texts::check_again())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.assistant_detect_subscription(window, cx)
                        })),
                ),
        )
    }

    fn assistant_ollama(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.assistant;
        // A model is chosen only for the stored address. If the field holds
        // another one, nothing is stored for it yet.
        let field = page.address_field.read(cx).value().trim().to_owned();
        let stored = match &page.source {
            AssistantSource::Ollama { model, address } if *address == field => Some(model.as_str()),
            _ => None,
        };

        let theme = cx.theme();
        let address_hint: Option<Div> = match &page.address {
            Ok(None) => None,
            Ok(Some(hint)) => Some(
                h_flex()
                    .gap_1p5()
                    .items_start()
                    .text_sm()
                    .text_color(theme.warning)
                    .child(Icon::new(Symbol::Info).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(hint.clone()),
                    ),
            ),
            Err(error) => Some(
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
                            .child(error.clone()),
                    ),
            ),
        };

        let models: AnyElement = match &page.models {
            None if page.load_models => {
                quiet(mail_texts::asking_ollama_models(), cx).into_any_element()
            }
            None => match stored {
                // Stored, but the list not fetched yet: the model as the only
                // button, chosen.
                Some(model) => self
                    .assistant_button_row(
                        "assistent-ollama-modell",
                        vec![(model.to_owned(), model.to_owned())],
                        Some(model),
                        cx,
                        |_, _, _, _| {},
                    )
                    .into_any_element(),
                None => quiet(mail_texts::no_models_fetched_yet(), cx).into_any_element(),
            },
            Some(Err(error)) => div()
                .text_sm()
                .whitespace_normal()
                .text_color(theme.danger)
                .child(error.clone())
                .into_any_element(),
            Some(Ok(list)) if list.is_empty() => {
                quiet(mail_texts::ollama_has_no_models_desktop(), cx).into_any_element()
            }
            Some(Ok(list)) => self
                .assistant_button_row(
                    "assistent-ollama-modell",
                    list.iter().map(|m| (m.clone(), m.clone())).collect(),
                    stored,
                    cx,
                    |this, model, window, cx| {
                        let address = this
                            .assistant
                            .address_field
                            .read(cx)
                            .value()
                            .trim()
                            .to_owned();
                        this.assistant_configure(
                            AssistantSource::Ollama { address, model },
                            window,
                            cx,
                        )
                    },
                )
                .into_any_element(),
        };

        group(
            "Ollama", // i18n: keep — product name
            Some(mail_texts::ollama_hint()),
            cx,
        )
        .child(
            h_flex()
                .gap_2()
                .items_end()
                .child(
                    v_flex()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(mail_texts::address()),
                        )
                        .child(text_field(
                            &page.address_field,
                            Input::new(&page.address_field).small(),
                        )),
                )
                .child(
                    Button::new("assistent-modelle-holen") // i18n: keep — element id
                        .outline()
                        .small()
                        .loading(page.load_models)
                        .disabled(page.load_models || page.address.is_err())
                        .label(mail_texts::fetch_models())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.assistant_fetch_models(window, cx)
                        })),
                ),
        )
        .children(address_hint)
        .child(labelled(mail_texts::model(), models, cx))
        .when(stored.is_none(), |group| {
            group.child(quiet(mail_texts::saved_when_model_chosen(), cx))
        })
    }

    /// One switch per account. Below it, when it is on, where the mails go.
    fn assistant_accounts(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.assistant;
        let target = target_sentence(&page.source);
        let off = page.source == AssistantSource::Off;
        let mut group = group(
            mail_texts::accounts(),
            Some(mail_texts::assistant_accounts_hint()),
            cx,
        );
        if self.accounts.is_empty() {
            return group.child(quiet(mail_texts::no_account_yet(), cx));
        }
        for (index, account) in self.accounts.iter().enumerate() {
            let since = page.consents.get(&account.id).copied().flatten();
            let id = account.id.clone();
            group = group.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex().child(
                            Switch::new(("assistent-konto", index))
                                .checked(since.is_some())
                                .disabled(off && since.is_none())
                                .label(format!("{} ({})", account.label, account.address))
                                .on_click(cx.listener(move |this, on: &bool, window, cx| {
                                    this.assistant_consent(id.clone(), *on, window, cx)
                                })),
                        ),
                    )
                    .when_some(since.zip(target.clone()), |row, (since, target)| {
                        row.child(
                            quiet(
                                mail_texts::target_switched_on_at(&target, timestamp_long(since)),
                                cx,
                            )
                            .pl_10()
                            .whitespace_normal(),
                        )
                    }),
            );
        }
        group.when(off, |group| {
            group.child(quiet(mail_texts::pick_source_first(), cx))
        })
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that pulls in `gpui_kit::*`, and its `test` shadows
    // `#[test]` (#7313).
    use super::{
        SourceChoice, claude_models, on_this_machine, origin, stored_sentence, target_sentence,
    };
    use mail_core::AssistantSource;

    fn ollama(address: &str) -> AssistantSource {
        AssistantSource::Ollama {
            address: address.into(),
            model: "llama3.1:8b".into(),
        }
    }

    fn subscription() -> AssistantSource {
        AssistantSource::ClaudeSubscription {
            path: None,
            model: None,
        }
    }

    /// Claude by subscription: the sentence from the task, origin and button.
    #[test]
    fn claude_subscription_target_origin_and_choice() {
        assert_eq!(
            target_sentence(&subscription()).as_deref(),
            Some(
                "Über dein installiertes claude geht an Anthropic (USA) nur, was du auf Knopfdruck \
                 bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim \
                 Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, \
                 beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine \
                 Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext. Abgerechnet \
                 wird über dein Abo."
            )
        );
        assert_eq!(origin(&subscription()).as_deref(), Some("von Claude (Abo)"));
        assert_eq!(
            SourceChoice::for_source(&subscription()),
            SourceChoice::ClaudeSubscription
        );
        assert!(
            SourceChoice::all()
                .iter()
                .any(|(choice, name)| *choice == SourceChoice::ClaudeSubscription
                    && *name == "Claude (Abo)")
        );
    }

    #[test]
    fn these_addresses_are_this_machine() {
        for address in [
            "http://127.0.0.1:11434",
            "http://localhost:11434",
            "http://LOCALHOST:11434/",
            "http://127.0.0.2:11434",
            "http://[::1]:11434",
            "https://localhost",
        ] {
            assert!(on_this_machine(address), "{address}");
        }
    }

    #[test]
    fn other_addresses_are_not_this_machine() {
        for address in [
            "http://192.168.1.20:11434",
            "http://100.97.56.232:11434",
            "https://ollama.example.org",
            "http://localhost.example.org:11434",
            "http://[fd00::1]:11434",
            "",
            "kein url",
        ] {
            assert!(!on_this_machine(address), "{address}");
        }
    }

    /// Every source names its target; "aus" has none.
    #[test]
    fn target_sentence_names_where_the_text_goes() {
        assert_eq!(target_sentence(&AssistantSource::Off), None);
        let own = [
            (
                AssistantSource::Anthropic {
                    model: "claude-sonnet-5-5".into(),
                },
                "An Anthropic (USA) geht nur, ",
            ),
            (
                ollama("http://127.0.0.1:11434"),
                "Alles bleibt auf diesem Rechner (Ollama unter http://127.0.0.1:11434).",
            ),
            (
                ollama("http://100.97.56.232:11434"),
                "An das Ollama unter http://100.97.56.232:11434 geht nur, ",
            ),
            (
                subscription(),
                "Über dein installiertes claude geht an Anthropic (USA)",
            ),
        ];
        for (source, start) in own {
            let sentence = target_sentence(&source).expect("sentence");
            assert!(sentence.starts_with(start), "{sentence}");
            // Which texts go out, for every action (keeper, 23.12.2026).
            for what in [
                "beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch",
                "beim Ordnervorschlag dazu die Namen deiner Ordner",
                "beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen",
                "bei Rechtschreibung und Umformulieren dein eigener Entwurfstext",
            ] {
                assert!(sentence.contains(what), "{sentence}");
            }
        }
    }

    /// No sentence promises anything about retention or training — nothing
    /// here backs that up (task #11762).
    #[test]
    fn target_sentence_promises_nothing_more() {
        for source in [
            AssistantSource::Anthropic {
                model: "claude-sonnet-5-5".into(),
            },
            ollama("http://127.0.0.1:11434"),
            ollama("http://192.168.1.20:11434"),
            subscription(),
        ] {
            let sentence = target_sentence(&source).unwrap().to_lowercase();
            for word in [
                "gelöscht",
                "speicher",
                "training",
                "trainiert",
                "tage",
                "sicher",
            ] {
                assert!(!sentence.contains(word), "{sentence} contains {word}");
            }
        }
    }

    /// After saving: the target, and whether the accounts have to be switched
    /// on again.
    #[test]
    fn stored_sentence_names_target_and_reset() {
        assert_eq!(
            stored_sentence(&AssistantSource::Off, true),
            "Der Assistent ist aus. Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein."
        );
        let claude = AssistantSource::Anthropic {
            model: "claude-sonnet-5-5".into(),
        };
        assert!(
            stored_sentence(&claude, false)
                .starts_with("Gespeichert. An Anthropic (USA) geht nur, ")
        );
        assert!(stored_sentence(&claude, true).ends_with("schalte sie unten neu ein."));
    }

    #[test]
    fn origin_names_source_and_for_ollama_the_model() {
        assert_eq!(origin(&AssistantSource::Off), None);
        assert_eq!(
            origin(&AssistantSource::Anthropic {
                model: "claude-opus-5-5".into()
            })
            .as_deref(),
            Some("von Claude")
        );
        assert_eq!(
            origin(&ollama("http://127.0.0.1:11434")).as_deref(),
            Some("von Ollama llama3.1:8b")
        );
    }

    #[test]
    fn source_choice_follows_the_saved_source() {
        assert_eq!(
            SourceChoice::for_source(&AssistantSource::Off),
            SourceChoice::Off
        );
        assert_eq!(
            SourceChoice::for_source(&AssistantSource::Anthropic {
                model: String::new()
            }),
            SourceChoice::Claude
        );
        assert_eq!(
            SourceChoice::for_source(&ollama("http://127.0.0.1:11434")),
            SourceChoice::Ollama
        );
    }

    /// Sonnet 5.5 is the default and comes first; a differently stored model
    /// gets its own button, a known one no second one.
    #[test]
    fn claude_models_default_first_and_own_added() {
        let known = claude_models(Some("claude-opus-5-5"));
        assert_eq!(known.len(), 3);
        assert_eq!(known[0].0, "claude-sonnet-5-5");
        assert_eq!(mail_ai_default(), known[0].0);

        let own_model = claude_models(Some("claude-fable-5-2"));
        assert_eq!(own_model.len(), 4);
        assert_eq!(own_model[3].0, "claude-fable-5-2");
        assert_eq!(claude_models(None).len(), 3);
    }

    /// The page's default is the core's.
    fn mail_ai_default() -> String {
        match AssistantSource::default_value() {
            AssistantSource::Anthropic { model } => model,
            other => panic!("default is {other:?}"),
        }
    }
}
