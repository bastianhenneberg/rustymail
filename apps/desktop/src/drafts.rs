//! Entwürfe in der Oberfläche: wann gesichert wird, und wie aus einer Zeile
//! im Ordner „Entwürfe" wieder eine Schreibmaske wird.
//!
//! Auf dieses Gerät nach jeder Pause im Tippen, spätestens alle paar
//! Sekunden; zum Server erst, wenn länger Ruhe ist oder die Maske zugeht.
//! Jede Fassung dort ist eine neue Nachricht, und die alte wird gelöscht —
//! das soll nicht im Takt der Tastatur geschehen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{ComposeKind, Core, Draft, DraftContent, FolderRole};

use crate::editor::ComposeEvent;
use crate::{ComposeForm, Mailbox, quiet, read_files, timestamp_long};

/// Key context of the compose form: Ctrl+Enter sends from anywhere in it.
pub(crate) const CONTEXT_COMPOSE: &str = "ComposeForm";

actions!(rustymail, [SendMail]);

/// Ctrl+Enter (⌘↩ on the Mac) sends, as in Outlook, Gmail, Thunderbird,
/// Spark and Mimestream. In the address fields the field itself reports it
/// (`InputEvent::PressEnter { secondary: true }`, see `watch`).
pub(crate) fn compose_keys() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        ctrl!("enter"),
        SendMail,
        Some(CONTEXT_COMPOSE),
    )]
}

/// A field of the mail header: no box, and the text starts where the
/// "Von" line does.
pub(crate) fn header_field(field: &Entity<InputState>) -> Input {
    Input::new(field).appearance(false).px_0()
}

/// One line of the mail header: a narrow grey label, then the field, a
/// rule below — a header, not a form of boxes.
pub(crate) fn header_row(label: &'static str, cx: &App) -> Div {
    h_flex()
        .min_h(px(40.0))
        .px_6()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().w(px(64.0)).flex_shrink_0().child(quiet(label, cx)))
}

/// So lange ruht die Tastatur, bevor gesichert wird.
const PAUSE: Duration = Duration::from_millis(800);
/// Wer ohne Pause tippt, wird trotzdem so oft gesichert.
const LATEST: Duration = Duration::from_secs(5);
/// So lange Ruhe, bevor der Entwurf zum Server geht.
const PAUSE_SERVER: Duration = Duration::from_secs(10);

/// Was die Maske über ihren Entwurf weiss.
pub(crate) struct DraftState {
    pub id: String,
    /// Die letzte vergebene Zahl (`Core::save_draft`).
    state: i64,
    /// Der höchste Stand, dessen Sicherung der Kern bestätigt hat. Erst wenn
    /// er `state` erreicht, ist gesichert, was zuletzt losgeschickt wurde.
    confirmed: i64,
    /// Was zuletzt gesichert wurde, am Anfang die Vorbelegung: Eine Antwort,
    /// in der niemand etwas geschrieben hat, ist kein Entwurf. `None` nach
    /// einem Fehler — dann gilt alles als ungesichert.
    saved: Option<DraftContent>,
    /// Ob es ihn im Kern schon gibt.
    created: bool,
    /// Dateien werden gerade gelesen. Jetzt zu senden hiesse: ohne sie.
    pub hangs_on: bool,
    /// Zählt die Änderungen an den Anhängen. Eine ältere Antwort des Kerns
    /// darf die neuere Liste nicht überschreiben.
    attachment_state: u64,
    unsaved_since: Option<Instant>,
    /// When the device last confirmed a save, as "HH:MM" for the header.
    saved_at: Option<String>,
    /// Warum die letzte Sicherung scheiterte — der Hinweis, wie er unten in
    /// der Maske steht.
    error: Option<String>,
    /// Der Stand, dessen Sicherung scheiterte.
    error_state: i64,
    /// Ein früherer Versand brach ab, und ob die Mail draussen ist, steht
    /// nicht fest (Bug #1851): Zeitpunkt des Versuchs. Die Maske fragt.
    pub sending_unclear_since: Option<i64>,
    /// Wird eine Uhr ersetzt, läuft die alte nicht mehr ab.
    _pause: Option<Task<()>>,
    _pause_server: Option<Task<()>>,
    _fields: Vec<Subscription>,
}

impl DraftState {
    pub(crate) fn new(id: String) -> Self {
        Self {
            id,
            state: 0,
            confirmed: 0,
            saved: None,
            created: false,
            hangs_on: false,
            attachment_state: 0,
            unsaved_since: None,
            saved_at: None,
            error: None,
            error_state: 0,
            sending_unclear_since: None,
            _pause: None,
            _pause_server: None,
            _fields: Vec::new(),
        }
    }

    /// Für die Kopfzeile der Maske.
    pub(crate) fn display(&self) -> Option<Display> {
        if self.error.is_some() {
            return Some(Display::NotSaved);
        }
        (self.created
            && self.saved.is_some()
            && self.unsaved_since.is_none()
            && self.confirmed >= self.state)
            .then_some(Display::Stored)
    }

    /// The time of the last confirmed save, for "Gespeichert · 03:42".
    pub(crate) fn saved_at(&self) -> Option<&str> {
        self.saved_at.as_deref()
    }

    /// Seit der letzten Sicherung getippt?
    fn unsaved(&self) -> bool {
        self.unsaved_since.is_some()
    }

    /// Eine Eingabe. Gibt zurück, seit wann ungesichert ist, und ob erst
    /// seit eben — dann ändert sich die Anzeige.
    fn changed(&mut self, now: Instant) -> (Instant, bool) {
        let new = self.unsaved_since.is_none();
        (*self.unsaved_since.get_or_insert(now), new)
    }

    /// Die Pause ist vorbei. Der Stand für den Kern, oder `None`, wenn schon
    /// gesichert ist, was in der Maske steht.
    fn save_starts(&mut self, content: &DraftContent) -> Option<i64> {
        self.unsaved_since = None;
        if self.saved.as_ref() == Some(content) {
            return None;
        }
        self.state += 1;
        self.saved = Some(content.clone());
        Some(self.state)
    }

    /// Der Kern hat geantwortet — auf `state`, mit dem `content` von damals.
    /// Die Antworten können sich überholen.
    fn save_back(&mut self, state: i64, content: DraftContent, error: Option<String>) {
        match error {
            None => {
                self.created = true;
                self.confirmed = self.confirmed.max(state);
                if state > self.error_state {
                    self.error = None;
                }
                // Der zuletzt losgeschickte ist gesichert — auch wenn ein
                // älterer dazwischen scheiterte und `saved` leerte.
                if state == self.state {
                    self.saved = Some(content);
                    self.saved_at = Some(chrono::Local::now().format("%H:%M").to_string());
                }
            }
            // Ein neuerer liegt schon: Der Kern behält den höheren Stand,
            // dieser Fehler hat nichts verloren.
            Some(_) if state <= self.confirmed => {}
            Some(error) => {
                self.saved = None;
                self.error = Some(error);
                self.error_state = state;
            }
        }
    }
}

/// Was die Kopfzeile der Maske über den Entwurf sagt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Display {
    Stored,
    NotSaved,
}

impl Display {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Display::Stored => "Entwurf gespeichert",
            Display::NotSaved => "Entwurf nicht gesichert",
        }
    }
}

impl ComposeForm {
    /// Ab hier zählt jede Eingabe. Was jetzt in den Feldern steht, gilt als
    /// Vorbelegung.
    pub(crate) fn watch(&mut self, window: &mut Window, cx: &mut Context<Mailbox>) {
        self.draft.saved = Some(self.content(cx));
        let mut fields: Vec<Subscription> = [&self.to, &self.cc, &self.bcc, &self.subject]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                    InputEvent::Change => this.draft_changed(window, cx),
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.send_compose(window, cx),
                    _ => {}
                })
            })
            .collect();
        fields.push(cx.subscribe_in(
            &self.text,
            window,
            |this, _, event, window, cx| match event {
                ComposeEvent::Changed => this.draft_changed(window, cx),
                ComposeEvent::Hint(hint) => {
                    this.hint = Some(hint.clone());
                    cx.notify();
                }
            },
        ));
        self.draft._fields = fields;
    }

    pub(crate) fn content(&self, cx: &App) -> DraftContent {
        let field = self.text.read(cx);
        DraftContent {
            account_id: self.account_id.clone(),
            kind: self.kind,
            reference_local_id: self.reference.clone(),
            to: self.to.read(cx).value().to_string(),
            cc: self.cc.read(cx).value().to_string(),
            bcc: self.bcc.read(cx).value().to_string(),
            subject: self.subject.read(cx).value().to_string(),
            text: field.document().as_text(),
            with_signature: self.with_signature,
            document: (!field.is_plain_text()).then(|| field.document().clone()),
        }
    }

    fn empty(&self, content: &DraftContent) -> bool {
        self.attachments.is_empty()
            && !self.draft.hangs_on
            && [&content.to, &content.cc, &content.bcc, &content.subject]
                .iter()
                .all(|field| field.trim().is_empty())
            && without_own_text(content.kind, &content.text)
    }
}

impl Mailbox {
    /// Das Textfeld der Maske mit dem Schalter „Formatiert / Nur Text“.
    /// The editor fills the compose form below the header (#11800): one
    /// scroll, the editor's own. A fixed box inside a scrolling column
    /// scrolled twice, and the caret followed only the inner one.
    pub(crate) fn compose_field_in_form(&self, compose_form: &ComposeForm) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .px_3()
            .pt_1()
            .child(compose_form.text.clone())
            .into_any_element()
    }

    /// "Nur Text" / "Formatiert schreiben", in the footer: a choice for the
    /// whole mail, not a tool for the text.
    pub(crate) fn compose_format_button(
        &self,
        compose_form: &ComposeForm,
        cx: &mut Context<Self>,
    ) -> Button {
        let plain_text = compose_form.text.read(cx).is_plain_text();
        let field = compose_form.text.clone();
        Button::new("schreibweise")
            .ghost()
            .xsmall()
            .label(if plain_text {
                "Formatiert schreiben"
            } else {
                "Nur Text"
            })
            .tooltip(if plain_text {
                "Mit Formatierung, Listen, Verweisen und Bildern"
            } else {
                "Ohne Formatierung — die Mail geht als reiner Text"
            })
            .on_click(cx.listener(move |_, _, _, cx| {
                field.update(cx, |field, cx| field.set_plain_text(!plain_text, cx));
            }))
    }
}

/// Nichts geschrieben. In einer neuen Mail zählt auch die Signatur allein
/// nicht; in einer Antwort steht darunter noch das Zitat.
pub(crate) fn without_own_text(kind: ComposeKind, text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || (kind == ComposeKind::New && text.starts_with("-- \n"))
}

/// Womit das Textfeld beginnt. Oben bleibt Platz zum Schreiben, darunter die
/// Signatur, bei Antworten zuletzt das Zitat — über ihm, weil der eigene
/// Text dort steht und die Signatur zu ihm gehört.
pub(crate) fn prefill(signature: Option<&str>, quote: Option<&str>) -> String {
    signature
        .into_iter()
        .chain(quote)
        .map(|part| format!("\n\n{part}"))
        .collect()
}

impl Mailbox {
    pub(crate) fn is_drafts(&self, folder_id: &str) -> bool {
        self.folder
            .iter()
            .any(|folder| folder.id == folder_id && folder.role == FolderRole::Drafts)
    }

    /// Zeigt die Liste gerade den Ordner „Entwürfe"?
    pub(crate) fn drafts_chosen(&self) -> bool {
        self.selected_folder
            .as_deref()
            .is_some_and(|id| self.is_drafts(id))
    }

    fn sending(&self) -> bool {
        self.compose
            .as_ref()
            .is_some_and(|compose_form| compose_form.running)
    }

    fn compose_form_with(&mut self, draft_id: &str) -> Option<&mut ComposeForm> {
        self.compose
            .as_mut()
            .filter(|compose_form| compose_form.draft.id == draft_id)
    }

    /// Nach jeder Eingabe in der Maske.
    pub(crate) fn draft_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let (since, new) = compose_form.draft.changed(Instant::now());
        // „Entwurf gespeichert“ stimmt ab jetzt nicht mehr.
        if new {
            cx.notify();
        }
        let wait = PAUSE.min(LATEST.saturating_sub(since.elapsed()));
        let clock = cx.background_executor().timer(wait);
        compose_form.draft._pause = Some(cx.spawn_in(window, async move |this, cx| {
            clock.await;
            this.update_in(cx, |this, window, cx| this.save_draft(window, cx))
                .ok();
        }));
    }

    /// Das Senden scheiterte, die Maske bleibt. Gesichert wurde davor; neu
    /// zu sichern ist nur, was währenddessen getippt wurde. Sonst bliebe
    /// „Entwurf gespeichert“ eine Pause lang weg, obwohl alles liegt.
    pub(crate) fn after_failed_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .compose
            .as_ref()
            .is_some_and(|compose_form| compose_form.draft.unsaved())
        {
            self.draft_changed(window, cx);
        }
    }

    /// Sichert auf dieses Gerät, im Hintergrund.
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        // Beim Senden ist schon gesichert; scheitert es, geht es hier weiter.
        if compose_form.running {
            return;
        }
        let content = compose_form.content(cx);
        let Some(state) = compose_form.draft.save_starts(&content) else {
            cx.notify();
            return;
        };
        // Bilder im Text liegen beim Entwurf, nicht im Dokument.
        let images = compose_form
            .text
            .update(cx, |field, _| field.take_new_images());
        let back = images.clone();
        let field = compose_form.text.clone();
        let id = compose_form.draft.id.clone();
        let then = content.clone();
        let attachment_state = compose_form.draft.attachment_state;
        let asked = id.clone();
        // Bug #1852: Einmal fehlte „Entwurf gespeichert“, nicht nachstellbar.
        // Die Dauer bis zur Antwort steht im Protokoll, damit das nächste
        // Mal zu sehen ist, ob die Antwort spät kam oder nur nicht gezeichnet
        // wurde.
        let dispatched = Instant::now();
        self.in_core(
            window,
            cx,
            async move {
                let attachments = core.save_draft(id.clone(), state, content).await?;
                if !images.is_empty() {
                    core.save_draft_images(id, images).await?;
                }
                Ok::<_, mail_core::CoreError>(attachments)
            },
            move |this, result, window, cx| {
                if result.is_err() {
                    field.update(cx, |field, _| field.return_images(&back));
                }
                tracing::debug!(
                    draft = %asked,
                    state,
                    duration_ms = dispatched.elapsed().as_millis() as u64,
                    success = result.is_ok(),
                    "Sicherung zurück"
                );
                let Some(compose_form) = this.compose_form_with(&asked) else {
                    tracing::debug!(draft = %asked, "Sicherung zurück, Maske schon zu");
                    return;
                };
                let hint = result
                    .as_ref()
                    .err()
                    .map(|error| format!("Der Entwurf ließ sich nicht sichern: {error}"));
                let before = compose_form.draft.error.clone();
                compose_form.draft.save_back(state, then, hint);
                let after = compose_form.draft.error.clone();
                match result {
                    Ok(attachments) => {
                        if compose_form.draft.attachment_state == attachment_state {
                            compose_form.attachments = attachments;
                        }
                        this.draft_to_server_soon(window, cx);
                        if this.drafts_chosen() {
                            this.reload_list(window, cx);
                        }
                    }
                    Err(error) => tracing::error!(%error, state, "Entwurf nicht gesichert"),
                }
                this.refresh_error_hint(before, after);
            },
        );
    }

    /// Sichert sofort und wartet darauf — vor allem, was die Maske schliesst
    /// oder auf ihrem Entwurf aufbaut. Ohne Netz, ein Schreibvorgang in der
    /// Datenbank; und nur so ist sicher, dass der Text liegt, BEVOR die
    /// Maske ihn loslässt.
    ///
    /// `create`: auch, wenn sich nichts geändert hat.
    fn save_draft_now(&mut self, create: bool, cx: &mut Context<Self>) -> bool {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return true;
        };
        let content = compose_form.content(cx);
        compose_form.draft._pause = None;
        compose_form.draft.unsaved_since = None;
        let images = compose_form
            .text
            .update(cx, |field, _| field.take_new_images());
        let unchanged = compose_form.draft.saved.as_ref() == Some(&content) && images.is_empty();
        if unchanged
            && (compose_form.draft.created || !create)
            && compose_form.draft.state_present()
        {
            return true;
        }
        compose_form.draft.state += 1;
        let id = compose_form.draft.id.clone();
        let state = compose_form.draft.state;
        let then = content.clone();
        let back = images.clone();
        let saved = self.runtime.block_on({
            let content = content.clone();
            async move {
                let attachments = core.save_draft(id.clone(), state, content).await?;
                if !images.is_empty() {
                    core.save_draft_images(id, images).await?;
                }
                Ok::<_, mail_core::CoreError>(attachments)
            }
        });
        if saved.is_err() {
            compose_form
                .text
                .update(cx, |field, _| field.return_images(&back));
        }
        let before = compose_form.draft.error.clone();
        let hint = saved
            .as_ref()
            .err()
            .map(|error| format!("Der Entwurf ließ sich nicht sichern: {error}"));
        compose_form.draft.save_back(state, then, hint);
        let after = compose_form.draft.error.clone();
        let ok = match saved {
            Ok(attachments) => {
                compose_form.attachments = attachments;
                true
            }
            Err(error) => {
                tracing::error!(%error, state, "Entwurf nicht gesichert");
                false
            }
        };
        self.refresh_error_hint(before, after);
        cx.notify();
        ok
    }

    /// Der Hinweis unten in der Maske folgt dem Fehler der Sicherung: Ein
    /// neuer steht dort, und einen, den eine spätere Sicherung erledigt hat,
    /// nimmt sie wieder weg — sofern dort nicht längst etwas anderes steht.
    fn refresh_error_hint(&mut self, before: Option<String>, after: Option<String>) {
        if after == before {
            return;
        }
        match after {
            Some(new) => self.hint = Some(new),
            None => {
                if self.hint == before {
                    self.hint = None;
                }
            }
        }
    }

    fn draft_to_server_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let account_id = compose_form.account_id.clone();
        let clock = cx.background_executor().timer(PAUSE_SERVER);
        compose_form.draft._pause_server = Some(cx.spawn_in(window, async move |this, cx| {
            clock.await;
            this.update_in(cx, |this, window, cx| {
                this.drafts_to_server(account_id, window, cx)
            })
            .ok();
        }));
    }

    /// Bringt die Entwürfe des Kontos zum Server. Scheitert das, ist nichts
    /// verloren und nichts zu melden: Der Text liegt hier, und jeder
    /// Abgleich versucht es wieder.
    pub(crate) fn drafts_to_server(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        // Hat der Server noch keinen solchen Ordner, legt der Kern ihn jetzt
        // an; dann muss er auch in die Seitenleiste.
        let folder_missing = self.selected_account.as_deref() == Some(account_id.as_str())
            && !self.folder.is_empty()
            && !self
                .folder
                .iter()
                .any(|folder| folder.role == FolderRole::Drafts);
        let asked = account_id.clone();
        self.in_core(
            window,
            cx,
            async move {
                core.sync_drafts(account_id.clone()).await?;
                if folder_missing {
                    return core.folders(account_id).await.map(Some);
                }
                Ok(None)
            },
            move |this, result, window, cx| match result {
                Ok(folder) => {
                    if let Some(folder) = folder
                        && this.selected_account.as_deref() == Some(asked.as_str())
                    {
                        this.folder = folder;
                    }
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
                Err(error) => tracing::warn!(%error, "Entwürfe noch nicht beim Server"),
            },
        );
    }

    /// Legt die offene Maske weg. Was darin steht, liegt danach in
    /// „Entwürfe" — ohne Rückfrage. `false`, wenn die Maske offen bleiben
    /// muss: Es wird gerade gesendet, oder das Sichern scheiterte.
    /// Opens the Cc (`cc`) or Bcc row and puts the cursor there.
    pub(crate) fn show_header_row(
        &mut self,
        cc: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let field = if cc {
            compose_form.show_cc = true;
            compose_form.cc.clone()
        } else {
            compose_form.show_bcc = true;
            compose_form.bcc.clone()
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn close_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(compose_form) = self.compose.as_ref() else {
            return true;
        };
        if compose_form.running {
            return false;
        }
        if compose_form.empty(&compose_form.content(cx)) {
            self.discard_compose(window, cx);
            return true;
        }
        if !self.save_draft_now(false, cx) {
            return false;
        }
        let Some(compose_form) = self.compose.take() else {
            return true;
        };
        self.hint = None;
        cx.notify();
        if compose_form.draft.created {
            if self.drafts_chosen() {
                self.reload_list(window, cx);
            }
            self.drafts_to_server(compose_form.account_id, window, cx);
        }
        true
    }

    /// Das Fenster geht zu. Nur sichern; zum Server bringt es der nächste
    /// Start. Geht das Sichern schief, bleibt das Fenster einmal offen und
    /// zeigt warum — beim zweiten Mal geht es zu, sonst käme man nie heraus.
    pub(crate) fn close_window(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(compose_form) = self.compose.as_ref() else {
            return true;
        };
        let already_warned = compose_form.draft.saved.is_none();
        compose_form.running
            || compose_form.empty(&compose_form.content(cx))
            || self.save_draft_now(false, cx)
            || already_warned
    }

    /// Nicht während des Sendens: Die Mail ginge trotzdem hinaus.
    pub(crate) fn discard_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.take()) else {
            return;
        };
        self.hint = None;
        cx.notify();
        let account_id = compose_form.account_id.clone();
        // Auch ohne angelegten Entwurf: Eine Sicherung kann noch unterwegs
        // sein, und die soll ihn nicht nachträglich wieder anlegen.
        self.in_core(
            window,
            cx,
            async move { core.discard_draft(compose_form.draft.id.clone()).await },
            move |this, result, window, cx| match result {
                Ok(()) => {
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                    this.drafts_to_server(account_id, window, cx);
                }
                Err(error) => {
                    this.hint = Some(format!("Der Entwurf ließ sich nicht verwerfen: {error}"))
                }
            },
        );
    }

    /// Vor dem Senden: Was in der Maske steht, muss im Entwurf stehen, denn
    /// der wird gesendet. `None`, wenn es nicht losgehen kann.
    pub(crate) fn draft_for_sending(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !self.save_draft_now(true, cx) {
            return None;
        }
        Some(self.compose.as_ref()?.draft.id.clone())
    }

    /// Hängt Dateien an. Der Entwurf wird dafür angelegt, falls es ihn noch
    /// nicht gibt — auch wer die Maske währenddessen schliesst, findet sie
    /// danach in „Entwürfe".
    pub(crate) fn attach_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.sending() || !self.save_draft_now(true, cx) {
            return;
        }
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        compose_form.draft.hangs_on = true;
        compose_form.draft.attachment_state += 1;
        let id = compose_form.draft.id.clone();
        let account_id = compose_form.account_id.clone();
        self.hint = None;
        cx.notify();
        let asked = id.clone();
        self.in_core(
            window,
            cx,
            async move {
                let (files, mut error) = tokio::task::spawn_blocking(move || read_files(&paths))
                    .await
                    .unwrap_or_else(|reason| (Vec::new(), vec![reason.to_string()]));
                let attachments = match files.is_empty() {
                    true => None,
                    false => match core.attach_to_draft(id, files).await {
                        Ok(attachments) => Some(attachments),
                        Err(reason) => {
                            error.push(reason.to_string());
                            None
                        }
                    },
                };
                (attachments, error)
            },
            move |this, (attachments, error), window, cx| {
                if !error.is_empty() {
                    this.hint = Some(error.join(" "));
                }
                if let Some(compose_form) = this.compose_form_with(&asked) {
                    compose_form.draft.hangs_on = false;
                    if let Some(attachments) = attachments {
                        compose_form.attachments = attachments;
                    }
                    this.draft_to_server_soon(window, cx);
                } else {
                    this.drafts_to_server(account_id, window, cx);
                }
            },
        );
    }

    /// Nimmt einen Anhang heraus, auch einen weitergeleiteten.
    pub(crate) fn remove_attachment(
        &mut self,
        position: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let meant = |compose_form: &ComposeForm| {
            compose_form
                .attachments
                .get(position)
                .map(|attachment| (attachment.id.clone(), attachment.file_name.clone()))
        };
        let Some((_, name)) = self.compose.as_ref().and_then(meant) else {
            return;
        };
        if self.sending() {
            return;
        }
        // Vor dem ersten Sichern tragen die Anhänge einer Weiterleitung noch
        // die Kennung des Originals; danach an derselben Stelle die eigene.
        if !self.save_draft_now(true, cx) {
            return;
        }
        let Some((attachment_id, _)) = self
            .compose
            .as_ref()
            .and_then(meant)
            .filter(|(_, now)| *now == name)
        else {
            return;
        };
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        compose_form.draft.attachment_state += 1;
        let id = compose_form.draft.id.clone();
        let asked = id.clone();
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.remove_draft_attachment(id, attachment_id).await },
            move |this, result, window, cx| match result {
                Ok(attachments) => {
                    if let Some(compose_form) = this.compose_form_with(&asked) {
                        compose_form.attachments = attachments;
                        this.draft_to_server_soon(window, cx);
                    }
                }
                Err(error) => this.hint = Some(error.to_string()),
            },
        );
    }

    /// Öffnet eine Zeile aus „Entwürfe" zum Weiterschreiben — statt sie als
    /// Gespräch zu zeigen.
    pub(crate) fn open_draft(
        &mut self,
        core: Arc<Core>,
        folder_id: String,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.back(cx);
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.open_draft(folder_id, key).await },
            |this, result, window, cx| match result {
                // Inzwischen eine andere Maske? Dann gilt die.
                Ok(_) if this.compose.is_some() => {}
                Ok(draft) => {
                    if draft.loses_formatting {
                        this.hint = Some(
                            "Dieser Entwurf kam mit Formatierung aus einem anderen Programm. \
                             Schreibst du hier weiter, bleibt davon nur der Text."
                                .to_owned(),
                        );
                    }
                    let account_id = draft.content.account_id.clone();
                    this.compose = Some(ComposeForm::from_draft(draft, window, cx));
                    this.load_signature(account_id, window, cx);
                    // Ein fremder ist jetzt ein eigener und hat damit eine
                    // neue Kennung in der Liste.
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
                Err(error) => {
                    this.hint = Some(error.to_string());
                    // Anderswo gesendet oder gelöscht: Die Zeile ist veraltet.
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
            },
        );
    }

    /// Über der Maske, wenn ein früherer Versand abbrach: Die Person
    /// entscheidet — „Trotzdem senden“ oder „Als gesendet behandeln“. Der
    /// Kern sendet so einen Entwurf nicht noch einmal von sich aus.
    pub(crate) fn sending_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let compose_form = self.compose.as_ref()?;
        let since = compose_form.draft.sending_unclear_since?;
        let text = format!(
            "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. \
             Beim Senden am {} brach die App ab.",
            timestamp_long(since)
        );
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().warning)
                .bg(cx.theme().warning.opacity(0.08))
                .child(div().text_sm().child(text))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("versand-trotzdem")
                                .small()
                                .label("Trotzdem senden")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_sending(false, window, cx)
                                })),
                        )
                        .child(
                            Button::new("versand-als-gesendet")
                                .small()
                                .label("Als gesendet behandeln")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_sending(true, window, cx)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn resolve_sending(&mut self, sent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_ref()) else {
            return;
        };
        if compose_form.running {
            return;
        }
        let id = compose_form.draft.id.clone();
        let account_id = compose_form.account_id.clone();
        let asked = id.clone();
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.resolve_draft_submission(id, sent).await },
            move |this, result, window, cx| match result {
                Ok(()) if sent => {
                    if this.compose_form_with(&asked).is_some() {
                        this.compose = None;
                    }
                    this.hint = Some("Als gesendet abgelegt.".to_owned());
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                    this.drafts_to_server(account_id, window, cx);
                }
                // „Trotzdem senden“: ausdrücklich gewollt, also gleich los.
                Ok(()) => {
                    if let Some(compose_form) = this.compose_form_with(&asked) {
                        compose_form.draft.sending_unclear_since = None;
                        this.send_compose(window, cx);
                    }
                }
                Err(error) => this.hint = Some(error.to_string()),
            },
        );
    }

    /// Gehört diese Zeile der Liste zur offenen Maske?
    pub(crate) fn row_is_form(&self, thread_id: &str) -> bool {
        self.compose.as_ref().is_some_and(|compose_form| {
            thread_id.strip_prefix("entwurf:") == Some(compose_form.draft.id.as_str())
        })
    }
}

impl DraftState {
    /// Ein im Hintergrund gesicherter Stand kann noch unterwegs sein; dann
    /// wird vor dem Schliessen lieber noch einmal gesichert.
    fn state_present(&self) -> bool {
        self.created || self.state == 0
    }

    pub(crate) fn off(draft: &Draft) -> Self {
        Self {
            state: draft.state,
            confirmed: draft.state,
            created: true,
            sending_unclear_since: draft.sending_unclear_since,
            ..Self::new(draft.id.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::{
        ComposeKind, Display, DraftContent, DraftState, Instant, prefill, without_own_text,
    };

    fn content(text: &str) -> DraftContent {
        DraftContent {
            account_id: "k".into(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: "a@b.de".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "B".into(),
            text: text.into(),
            with_signature: false,
            document: None,
        }
    }

    /// Bug #1852: Wann „Entwurf gespeichert“ steht — in der Reihenfolge,
    /// in der `draft_changed` und `save_draft` den Stand ändern.
    #[test]
    fn the_display_follows_saving_a_new_mail() {
        let mut state = DraftState::new("e".into());
        // Maske offen, Vorbelegung gemerkt: nichts gesichert, nichts gezeigt.
        state.saved = Some(content(""));
        assert_eq!(state.display(), None);
        // Getippt.
        state.unsaved_since = Some(Instant::now());
        assert_eq!(state.display(), None);
        // Pause vorbei, Sicherung unterwegs: noch nicht angelegt.
        state.unsaved_since = None;
        state.saved = Some(content("Hallo"));
        assert_eq!(state.display(), None);
        // Antwort da.
        state.created = true;
        assert_eq!(state.display(), Some(Display::Stored));
        // Weitergetippt: weg, bis die nächste Sicherung beginnt.
        state.unsaved_since = Some(Instant::now());
        assert_eq!(state.display(), None);
        state.unsaved_since = None;
        assert_eq!(state.display(), Some(Display::Stored));
        // Fehler beim Sichern: nicht behaupten, es sei gesichert.
        state.saved = None;
        assert_eq!(state.display(), None);
    }

    /// Eine Maske, deren erste Sicherung bestätigt ist.
    fn saved_with(text: &str) -> DraftState {
        let mut state = DraftState::new("e".into());
        state.saved = Some(content(""));
        state.changed(Instant::now());
        let first_one = state.save_starts(&content(text)).unwrap();
        state.save_back(first_one, content(text), None);
        assert_eq!(state.display(), Some(Display::Stored));
        state
    }

    /// Bug #1852, Lücke 1: Scheitert die Sicherung, steht das in der
    /// Kopfzeile — der Hinweis unten liegt unter dem Textfeld und ist ohne
    /// Scrollen nicht zu sehen. Gelingt eine spätere, ist er weg.
    #[test]
    fn a_failed_save_stays_in_the_header_until_a_later_one_succeeds() {
        let mut state = saved_with("Hallo");
        state.changed(Instant::now());
        let second = state.save_starts(&content("Hallo Welt")).unwrap();
        state.save_back(second, content("Hallo Welt"), Some("voll".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        // Weitergetippt: ungesichert bleibt ungesichert.
        state.changed(Instant::now());
        assert_eq!(state.display(), Some(Display::NotSaved));
        let third = state.save_starts(&content("Hallo Welt!")).unwrap();
        state.save_back(third, content("Hallo Welt!"), None);
        assert_eq!(state.display(), Some(Display::Stored));
    }

    /// Bug #1852, Lücke 4: Die Antworten überholen sich. Kommt der Fehler
    /// eines älteren Stands nach dem Erfolg des neueren, ist der Entwurf
    /// trotzdem gesichert — der Kern hält den höheren Stand.
    #[test]
    fn a_late_error_of_an_older_state_does_not_take_the_display_away() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(new, content("ABC"), None);
        state.save_back(old_save, content("AB"), Some("gesperrt".into()));
        assert_eq!(state.display(), Some(Display::Stored));
        // Und nichts gilt als ungesichert: Dieselbe Eingabe sichert nicht neu.
        assert_eq!(state.save_starts(&content("ABC")), None);
    }

    /// Lücke 4, andersherum: Der ältere scheitert zuerst, der neuere ist noch
    /// unterwegs und gelingt dann. Gesichert ist der neuere — die Anzeige
    /// kommt zurück, ohne dass noch einmal getippt wird.
    #[test]
    fn success_of_the_newer_state_restores_the_display_after_an_error() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(old_save, content("AB"), Some("gesperrt".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        state.save_back(new, content("ABC"), None);
        assert_eq!(state.display(), Some(Display::Stored));
        assert_eq!(state.save_starts(&content("ABC")), None);
    }

    /// Lücke 4, dritter Fall: Ein später Erfolg eines älteren Stands sagt
    /// nichts über den neueren. Solange dessen Antwort fehlt, steht nicht
    /// „gespeichert"; scheitert er, steht „nicht gesichert".
    #[test]
    fn a_late_success_of_an_older_state_claims_nothing_about_the_newer() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(old_save, content("AB"), None);
        assert_eq!(state.display(), None);
        state.save_back(new, content("ABC"), Some("voll".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        // Der neuere ist nicht gesichert: Er wird beim nächsten Mal wieder versucht.
        assert_eq!(state.save_starts(&content("ABC")), Some(new + 1));
    }

    /// Lücke 3: Die erste Eingabe nach einer Sicherung meldet, dass sich die
    /// Anzeige ändert — sonst steht „gespeichert" beim Tippen weiter, bis
    /// irgendetwas anderes neu zeichnet. Weitere Eingaben melden nichts.
    #[test]
    fn the_first_input_after_saving_changes_the_display() {
        let mut state = saved_with("A");
        let (_, new) = state.changed(Instant::now());
        assert!(new);
        assert_eq!(state.display(), None);
        let (_, new) = state.changed(Instant::now());
        assert!(!new);
    }

    /// Lücke 2 (Senden läuft): `save_draft` kehrt dann vorher zurück,
    /// der Stand bleibt ungesichert, bis das Senden scheitert und
    /// `draft_changed` neu sichert. Was der Stand dabei tun muss: die
    /// alte Zeit behalten, damit SPAETESTENS gleich greift.
    #[test]
    fn typed_while_sending_stays_unsaved_with_the_first_time() {
        let mut state = saved_with("A");
        let early = Instant::now();
        state.changed(early);
        let (since, new) = state.changed(Instant::now());
        assert_eq!((since, new), (early, false));
        assert_eq!(state.display(), None);
        assert!(state.unsaved());
        // Senden gescheitert, Pause vorbei: Was getippt wurde, geht in den Kern.
        assert!(state.save_starts(&content("A und mehr")).is_some());
    }

    /// Lücke 2, andersherum: Nichts getippt, während gesendet wurde. Nach
    /// dem Scheitern ist nichts ungesichert — die Anzeige bleibt stehen.
    #[test]
    fn without_input_while_sending_the_display_stays_after_failure() {
        let state = saved_with("A");
        assert!(!state.unsaved());
        assert_eq!(state.display(), Some(Display::Stored));
    }

    #[test]
    fn the_signature_stands_above_the_quote() {
        assert_eq!(prefill(None, None), "");
        assert_eq!(prefill(Some("-- \nB"), None), "\n\n-- \nB");
        assert_eq!(prefill(None, Some("> x")), "\n\n> x");
        assert_eq!(prefill(Some("-- \nB"), Some("> x")), "\n\n-- \nB\n\n> x");
    }

    #[test]
    fn the_signature_alone_is_no_message() {
        assert!(without_own_text(ComposeKind::New, "\n\n-- \nBastian"));
        assert!(without_own_text(ComposeKind::Reply, " \n"));
        assert!(!without_own_text(ComposeKind::New, "Hallo\n\n-- \nBastian"));
        // Darunter steht das Zitat; das war schon immer erlaubt.
        assert!(!without_own_text(ComposeKind::Reply, "\n\n-- \nB\n\n> x"));
    }
}
