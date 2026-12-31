//! The desktop UI: Linux, macOS and Windows from one binary.
//!
//! Drawn with GPUI and the components from gpui-kit, without a WebView. That
//! includes the mail text: whatever HTML a message carries, the core has
//! broken it down into a flat document model, and this app draws it with
//! its own means. A browser in the window does not go in here, and not just
//! as a matter of taste: it would bring a script runtime and its own network
//! access into the display of foreign mail.
//!
//! The UI holds no state the core does not know. It asks, displays, and
//! sends commands — nothing it decides here may be decided differently on
//! iOS or Android.

/// The shortcut for binding: `ctrl-…` on Linux and Windows, `cmd-…` on the
/// Mac. Not `secondary-…`: `KeyBinding::new` in gpui 0.3 does not resolve
/// it, it aborts at startup instead (measured on 18.12.2026 on macOS).
#[cfg(not(target_os = "macos"))]
macro_rules! ctrl {
    ($t:literal) => {
        concat!("ctrl-", $t)
    };
}
#[cfg(target_os = "macos")]
macro_rules! ctrl {
    ($t:literal) => {
        concat!("cmd-", $t)
    };
}

/// The same shortcut as it appears in the hint: "Strg+B" on Linux and
/// Windows ("Ctrl+B" in English), "⌘B" on the Mac.
#[cfg(not(target_os = "macos"))]
macro_rules! shortcut {
    (shift $t:literal) => {
        format!(
            "{}+{}+{}",
            mail_texts::key_ctrl(),
            mail_texts::key_shift(),
            $t
        )
    };
    ($t:literal) => {
        format!("{}+{}", mail_texts::key_ctrl(), $t)
    };
}
#[cfg(target_os = "macos")]
macro_rules! shortcut {
    (shift $t:literal) => {
        String::from(concat!("⇧⌘", $t))
    };
    ($t:literal) => {
        String::from(concat!("⌘", $t))
    };
}

mod account_password;
mod account_setup;
mod account_sync;
mod area_switch;
mod assistant;
mod assistant_panel;
mod assistant_settings;
mod browser_login;
mod color_scheme;
mod component_texts;
mod context_menu;
mod drafts;
mod drag;
mod editor;
mod empty_trash;
mod folder_review;
mod formatted_copy;
mod folder_tree;
mod keyring_store;
mod language_choice;
mod legacy_cleanup;
mod link;
mod list_options;
mod mail_font;
#[cfg(unix)]
mod module_rail;
mod multi_select;
mod notification;
mod paging;
mod pane_widths;
mod remote_content;
mod selectable_text;
mod sender_avatar;
mod settings;
mod sidebar_collapse;
mod signature;
#[cfg(unix)]
mod tasks_view;
mod text_field;
mod text_selection;
mod timeline;
mod view_panel;
#[cfg(unix)]
mod wabe_install;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement, Scrollbar, ScrollbarMode};
use gpui_kit::component::select::SelectEvent;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, Theme, ThemeMode, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use color_scheme::ColorScheme;
use mail_core::document::{Block, MailDocument, TextSection};
use mail_core::{
    AccountArea, AccountChange, AccountInfo, AccountSettings, Address, AttachmentInfo, AuthMethod,
    ComposeKind, ComposeTemplate, ConnectionSettings, Core, CoreConfig, DraftContent, DraftFile,
    Event, EventListener, FolderInfo, FolderRole, Health, Keyring, MailProtocol, MessageInfo,
    NewAccount, Provider, SearchHit, SearchResult, TextPiece, ThreadSummary, TlsMode,
};

const SERVICE: &str = "rustymail";

/// Height of the header bars above the list and the reading pane. The same
/// height, so that their bottom edges form one line.
const HEADER_HEIGHT: f32 = 52.0;

/// Height of a row in the conversation list; all rows are the same height.
const LINE_HEIGHT: f32 = 60.0;
/// Space below a horizontally scrolling mail for its scrollbar, so that the
/// bar does not lie over the last line.
const SCROLLBAR: f32 = 12.0;

/// How many of a folder's newest mails already get their text after the
/// sync. Enough for what one clicks after opening a folder; not so many that
/// a large folder loads for minutes.
const PRELOAD: u32 = 25;

/// This many hits are shown by the search. Whoever needs more types one more word.
const SEARCH_HITS: u32 = 100;

/// This many messages are added by one pass of the search index rebuild.
/// Small enough that the database is free in between; each pass is committed
/// on its own.
const REBUILD_STACK: u32 = 200;

actions!(rustymail, [OpenSearch, Undo, SyncAccount]);

/// Size of the sender avatar in the reading pane.
const AVATAR: f32 = 36.0;
/// Middle of the circle of a collapsed message (top spacing + half the
/// circle): this is where the timeline's line meets the circle.
const CARD_CLOSED_MIDDLE: f32 = 8.0 + AVATAR / 2.0;
/// The same for an open message.
const CARD_OPEN_MIDDLE: f32 = 8.0 + AVATAR / 2.0;

// Icons that gpui-kit does not bring on its own. Selected, not the whole
// catalogue: every icon ends up in the binary.
gpui_kit::assets::icon_assets!(
    MailIcons,
    [
        Archive,
        File,
        FilePen,
        Forward,
        Inbox,
        Mail,
        MailOpen,
        OctagonAlert,
        Paperclip,
        Download,
        Reply,
        ReplyAll,
        Send,
        SquarePen,
        Trash,
        Folder,
        Star,
        StarFill,
        Settings,
        TriangleAlert,
        ExternalLink,
        Search,
        X,
        AlarmClock,
        Undo2,
        CalendarDays,
        ListFilter,
        ChevronLeft,
        ChevronRight,
        Lightbulb,
        RefreshCw,
        Sparkles,
        // The rail and the tasks.
        ListTodo,
        List,
        Pencil,
        Copy
    ]
);

/// First the app's own icons, then everything gpui-kit needs itself.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(content) = MailIcons.load(path)? {
            return Ok(Some(content));
        }
        match editor::Icons.load(path)? {
            Some(content) => Ok(Some(content)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = MailIcons.list(path)?;
        all.extend(editor::Icons.list(path)?);
        all.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(all)
    }
}

/// An icon from the Lucide set.
type Symbol = gpui_kit::assets::IconName;

fn main() -> std::process::ExitCode {
    // Like `fmt::init()`, but with the core's fixed filter: the crates that
    // talk to the server log at most `debug`, even with RUST_LOG=trace. On
    // `trace` they would show the login with the password.
    {
        use tracing_subscriber::prelude::*;
        tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::from_default_env())
            .with(tracing_subscriber::filter::filter_fn(|notice| {
                mail_core::log_allowed(notice.target(), *notice.level())
            }))
            .with(tracing_subscriber::fmt::layer())
            .init();
    }

    // Before any text: the language of the app and the core alike — the
    // choice in the settings, German while nobody has chosen. The
    // subcommands speak it too.
    language_choice::LanguageChoice::read_from(&language_choice::LanguageChoice::file(&data_dir()))
        .apply();

    // The core is tokio code: async-imap, reqwest and the timers expect a
    // tokio runtime. GPUI has its own executor and does not know tokio. So
    // the core runs on its own runtime in the background, and the UI only
    // waits for the result — a `JoinHandle` can be awaited in any executor.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("rustymail-kern")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{}", mail_texts::no_tokio_runtime(error));
            std::process::exit(1);
        }
    };
    // The subcommands need no window, so they are decided before GPUI.
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    if command.as_deref() == Some(account_setup::COMMAND.as_ref()) {
        return account_setup::run(args, &runtime);
    }
    if command.as_deref() == Some(account_password::COMMAND.as_ref()) {
        return account_password::run(args, &runtime);
    }
    legacy_cleanup::clean_up(&SystemKeyring, Path::new(&data_dir()));

    let handle = runtime.handle().clone();
    // `Core::new` runs on the main thread; whatever tokio parts it creates
    // should find the runtime above.
    let _entered = runtime.enter();

    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        component_texts::install();
        // What the app calls itself in system notifications. Before the
        // first window and the first notification (see GPUI).
        cx.set_app_identity("rustymail", "RustyMail");
        // "/" only where nobody is typing — otherwise no mail could contain
        // a slash any more. Esc outside a field closes the search just as in
        // the search field (there the field passes it up).
        cx.bind_keys(mailbox_keys());
        #[cfg(unix)]
        cx.bind_keys(module_rail::module_keys());
        cx.bind_keys(drafts::compose_keys());
        cx.bind_keys(text_field::field_keys());
        editor::bind_keys(cx);
        #[cfg(target_os = "macos")]
        mac_menu(cx);
        // Before the first window: the choice applies from the first frame,
        // not only after a flash in the wrong color. "Wie das System" asks
        // the platform here; once the window stands, its own appearance
        // takes over (`Mailbox::new`).
        let mode = ColorMode::stored();
        let schema = ColorScheme::read_from(&ColorScheme::file(&data_dir()));
        schema.apply(mode.resolved(cx.window_appearance()), cx);
        #[cfg(target_os = "linux")]
        choose_font_with_bold_face(cx);

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(
                None,
                size(px(1280.0), px(800.0)),
                cx,
            )),
            titlebar: Some(TitlebarOptions {
                title: Some("RustyMail".into()),
                ..Default::default()
            }),
            // The window id must match the launcher entry
            // (`StartupWMClass=rustymail`). Without it the compositor
            // assigns the window to no program: no icon in the bar, and a
            // second launch seems to open something foreign.
            app_id: Some("rustymail".to_owned()),
            ..Default::default()
        };

        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| Mailbox::new(handle, window, cx))
        })
        .detach_and_log_err(cx);
    });
    std::process::ExitCode::SUCCESS
}

/// Light, dark or like the system — the choice in the settings.
///
/// It is a matter of the device, not the account, and of the UI, not the
/// core: iOS and Android have their own ways for it. That is why it is not
/// in the database but stored as one word in a file next to it
/// ([`ColorMode::file`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ColorMode {
    Light,
    Dark,
    /// Follows the system's appearance, even when it changes. Default:
    /// whoever has chosen nothing gets what their system shows.
    #[default]
    System,
}

impl ColorMode {
    fn all() -> [(ColorMode, &'static str); 3] {
        [
            (ColorMode::Light, mail_texts::appearance_light()),
            (ColorMode::Dark, mail_texts::appearance_dark()),
            (ColorMode::System, mail_texts::appearance_system()),
        ]
    }

    fn word(self) -> &'static str {
        match self {
            ColorMode::Light => "hell",
            ColorMode::Dark => "dunkel",
            ColorMode::System => "system",
        }
    }

    /// Anything unknown or broken is "Wie das System" — a file someone has
    /// edited by hand should not stop the app.
    fn from_word(word: &str) -> Self {
        match word.trim() {
            "hell" => ColorMode::Light,
            "dunkel" => ColorMode::Dark,
            _ => ColorMode::System,
        }
    }

    fn file() -> PathBuf {
        Path::new(&data_dir()).join("darstellung")
    }

    fn stored() -> Self {
        Self::read_from(&Self::file())
    }

    fn save(self) -> std::io::Result<()> {
        self.save_to(&Self::file())
    }

    /// No file (first start) means "Wie das System".
    fn read_from(target: &Path) -> Self {
        std::fs::read_to_string(target)
            .map(|content| Self::from_word(&content))
            .unwrap_or_default()
    }

    /// Writes via a temporary file: if writing breaks off, the old choice
    /// stays instead of half a new one.
    fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("neu"); // i18n: keep — a stored name
        std::fs::write(&temporary, format!("{}\n", self.word()))?;
        std::fs::rename(temporary, target)
    }

    /// Light or dark, for this system appearance.
    fn resolved(self, system: WindowAppearance) -> ThemeMode {
        match self {
            ColorMode::Light => ThemeMode::Light,
            ColorMode::Dark => ThemeMode::Dark,
            ColorMode::System => system.into(),
        }
    }
}

/// The color scheme "Standard": the colors of a mail program instead of
/// gpui-kit's default. Applied by [`ColorScheme::apply`].
///
/// The default is almost black with white primary buttons — built for
/// tools, not for a window one reads in for hours. Here: three shades of
/// gray that set the columns apart, and ONE blue for everything that acts
/// or is selected. Nothing else is colored.
///
/// Dark: sidebar darkest, reading pane lightest. Light mirrors that: sidebar
/// most clearly tinted, reading pane white — where reading happens, the
/// contrast to the text is greatest. In light mode the blue is one step
/// deeper (#2563eb instead of #3b82f6): white on the lighter blue only
/// reaches 3.7:1, on the deeper one 5.2:1.
fn set_colors(mode: ThemeMode, cx: &mut App) {
    let color = |rgb: u32| -> Hsla { gpui_kit::rgb(rgb).into() };
    // Through `update`, not `global_mut`: only then does gpui-kit catch up
    // the color tokens the buttons are drawn from.
    match mode {
        ThemeMode::Dark => Theme::update(cx, |theme| {
            let blue = color(0x3b82f6);
            theme.background = color(0x1b1c1f);
            theme.foreground = color(0xe6e7ea);
            theme.sidebar = color(0x141517);
            theme.sidebar_foreground = color(0xd4d6db);
            theme.sidebar_border = color(0x26282c);
            theme.border = color(0x2a2c31);
            theme.muted = color(0x24262a);
            theme.muted_foreground = color(0x959aa4);
            theme.list_hover = color(0x222429);
            theme.list_active = color(0x1f3354);
            theme.list_active_border = blue;
            theme.secondary = color(0x25272c);
            theme.secondary_hover = color(0x2d3035);
            theme.secondary_active = color(0x33363c);
            theme.primary = blue;
            theme.primary_hover = color(0x4f8ff7);
            theme.primary_active = color(0x2f6fdc);
            theme.primary_foreground = color(0xffffff);
            theme.button_primary = blue;
            theme.button_primary_hover = color(0x4f8ff7);
            theme.button_primary_active = color(0x2f6fdc);
            theme.button_primary_foreground = color(0xffffff);
            theme.link = color(0x6ea4ff);
            theme.link_hover = color(0x8cb8ff);
            theme.ring = blue;
        }),
        ThemeMode::Light => Theme::update(cx, |theme| {
            let blue = color(0x2563eb);
            theme.background = color(0xffffff);
            theme.foreground = color(0x1d1f23);
            theme.sidebar = color(0xeef0f3);
            theme.sidebar_foreground = color(0x2b2e34);
            theme.sidebar_border = color(0xdcdfe4);
            theme.border = color(0xe2e4e8);
            theme.muted = color(0xf1f2f4);
            theme.muted_foreground = color(0x5c626c);
            theme.list_hover = color(0xe9ebef);
            theme.list_active = color(0xdde8fc);
            theme.list_active_border = blue;
            theme.secondary = color(0xf1f2f4);
            theme.secondary_hover = color(0xe7e9ec);
            theme.secondary_active = color(0xdee1e5);
            theme.primary = blue;
            theme.primary_hover = color(0x1d4ed8);
            theme.primary_active = color(0x1e40af);
            theme.primary_foreground = color(0xffffff);
            theme.button_primary = blue;
            theme.button_primary_hover = color(0x1d4ed8);
            theme.button_primary_active = color(0x1e40af);
            theme.button_primary_foreground = color(0xffffff);
            theme.link = color(0x1d5fd6);
            theme.link_hover = color(0x1e40af);
            theme.ring = blue;
            // "Konto entfernen": the default (red-600 on pink) is below
            // 4.5:1. One step deeper it reads well without getting louder.
            theme.button_danger_foreground = color(0xb91c1c);
        }),
    }
}

/// On Linux, choose a font that comes with real bold faces.
///
/// On Linux GPUI does not evaluate the weight axis of variable fonts
/// (gpui 0.3, measured on 13.12.2026). Adwaita Sans, the default on GNOME
/// and Omarchy, is such a font: all weights are in one file, and GPUI draws
/// only the regular one from it. Bold in the mail text and unread rows would
/// then look like everything else — and "unread" is information, not
/// decoration.
///
/// On macOS and Windows the system draws the font itself; the problem does
/// not exist there, and the system font stays.
#[cfg(target_os = "linux")]
fn choose_font_with_bold_face(cx: &mut App) {
    const WITH_BOLD_FACE: [&str; 3] = ["Noto Sans", "Liberation Sans", "DejaVu Sans"];

    let present = cx.text_system().all_font_names();
    match WITH_BOLD_FACE
        .iter()
        .find(|family| present.iter().any(|name| name == *family))
    {
        Some(family) => {
            tracing::info!(%family, "UI font with bold face");
            Theme::global_mut(cx).font_family = (*family).into();
        }
        None => tracing::warn!("no font with its own bold face found — bold text may be missing"),
    }
}

/// The keys of the mailbox. As a list without `App`, so that a test creates
/// every binding once (see `editor::keys`).
fn mailbox_keys() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(ctrl!("f"), OpenSearch, Some("Mailbox")),
        // Sync the account of the open folder (#11907). Neither key means
        // anything in an input field or the editor, so they work there too.
        KeyBinding::new("f5", SyncAccount, Some("Mailbox")),
        KeyBinding::new(ctrl!("r"), SyncAccount, Some("Mailbox")),
        KeyBinding::new("/", OpenSearch, Some("Mailbox && !Input && !ComposeField")),
        KeyBinding::new("escape", Escape, Some("Mailbox && !Input && !ComposeField")),
        // The older shortcut for copying; gpui-base binds Ctrl+C only.
        KeyBinding::new(
            "ctrl-insert",
            gpui_kit::base::input::Copy,
            Some("Mailbox && !Input && !ComposeField"),
        ),
        // In an input field Ctrl+Z undoes the text, otherwise the latest
        // move.
        KeyBinding::new(ctrl!("z"), Undo, Some("Mailbox && !Input && !ComposeField")),
        // Multi-select (#11780): Delete for the selection or the open one,
        // Ctrl+A for the whole list.
        KeyBinding::new(
            "delete",
            multi_select::DeleteThreads,
            Some("Mailbox && !Input && !ComposeField"),
        ),
        KeyBinding::new(
            ctrl!("a"),
            multi_select::SelectAllThreads,
            Some("Mailbox && !Input && !ComposeField"),
        ),
    ]
}

#[cfg(target_os = "macos")]
actions!(rustymail, [Quit]);

/// On the Mac every app has a menu in the bar at the top and ⌘Q to quit.
/// When the last window is closed there, an app otherwise keeps running
/// without anything of it being visible — here there is only the one
/// window, so the app ends with it. On Linux and Windows GPUI ends by itself
/// with the last window.
#[cfg(target_os = "macos")]
fn mac_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.set_menus([Menu {
        name: "RustyMail".into(),
        items: vec![MenuItem::action(mail_texts::quit_rustymail(), Quit)],
        disabled: false,
    }]);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

/// Credentials on the desktop: Apple Keychain, Windows Credential Manager,
/// or the Secret Service over D-Bus. Which one is decided by `keyring`
/// based on the operating system. On Windows the implementation in
/// `keyring_store.rs` applies: there a long token does not fit into one
/// entry (Bug #1841).
struct SystemKeyring;

#[cfg(not(windows))]
impl Keyring for SystemKeyring {
    fn read(&self, id: String) -> mail_core::Result<Option<String>> {
        match entry(&id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            // "Not there" is not an error: at the first start nothing is there.
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(mail_core::CoreError::Store {
                reason: mail_texts::keyring_unreadable_desktop(error),
            }),
        }
    }

    fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
        entry(&id)?
            .set_password(&secret)
            .map_err(|error| mail_core::CoreError::Store {
                reason: mail_texts::keyring_unwritable(error),
            })
    }

    fn delete(&self, id: String) -> mail_core::Result<()> {
        match entry(&id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(mail_core::CoreError::Store {
                reason: mail_texts::keyring_entry_undeletable(error),
            }),
        }
    }
}

#[cfg(not(windows))]
fn entry(id: &str) -> mail_core::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).map_err(|error| mail_core::CoreError::Store {
        reason: mail_texts::keyring_unreachable(error),
    })
}

/// Events from the core. The callback comes from a foreign thread, and GPUI
/// wants changes to the state on its own thread — so a channel that a task
/// of the UI reads (`Mailbox::core_reports`), instead of access to the state
/// from outside.
struct ChannelListener(tokio::sync::mpsc::UnboundedSender<Event>);

impl EventListener for ChannelListener {
    fn on_event(&self, event: Event) {
        tracing::debug!(?event, "core reports");
        // If the window is closed, nobody is listening any more — not an error.
        let _ = self.0.send(event);
    }
}

/// The input fields of an account — for creating as for editing. Each is
/// its own state in GPUI (cursor, selection, undo); they are only read when
/// saving.
struct Fields {
    label: Entity<InputState>,
    sender_name: Entity<InputState>,
    address: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    smtp_host: Entity<InputState>,
    smtp_port: Entity<InputState>,
    jmap_session: Entity<InputState>,
    /// Multi-line, hence a different field type than the others.
    signature: Entity<TextareaState>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<Mailbox>) -> Self {
        let mut field = |default: &str, hidden: bool| {
            let default = default.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(default)
                    .masked(hidden)
            })
        };
        Self {
            label: field("", false),
            sender_name: field("", false),
            address: field("", false),
            host: field("", false),
            port: field("993", false),
            username: field("", false),
            // Not just cosmetics: a password shown in plain text in the
            // window ends up in every screenshot and on every screen someone
            // glances over.
            password: field("", true),
            smtp_host: field("", false),
            smtp_port: field("", false),
            jmap_session: field("", false),
            signature: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder(mail_texts::signature_placeholder())
            }),
        }
    }

    fn read(&self, protocol: MailProtocol, tls_mode: TlsMode, cx: &App) -> Form {
        let value = |field: &Entity<InputState>| field.read(cx).value().to_string();
        Form {
            protocol,
            tls_mode,
            label: value(&self.label),
            sender_name: value(&self.sender_name),
            address: value(&self.address),
            host: value(&self.host),
            port: value(&self.port),
            username: value(&self.username),
            password: value(&self.password),
            smtp_host: value(&self.smtp_host),
            smtp_port: value(&self.smtp_port),
            jmap_session: value(&self.jmap_session),
        }
    }

    fn set(&self, values: [(&Entity<InputState>, String); 10], window: &mut Window, cx: &mut App) {
        for (field, value) in values {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
    }

    /// Empty for a new account. The password too: taking it out of the UI as
    /// soon as it is in the keyring means not keeping it in memory for the
    /// lifetime of the window without reason.
    fn clear(&self, window: &mut Window, cx: &mut App) {
        self.set(
            [
                (&self.label, String::new()),
                (&self.sender_name, String::new()),
                (&self.address, String::new()),
                (&self.host, String::new()),
                (&self.port, "993".to_owned()),
                (&self.username, String::new()),
                (&self.password, String::new()),
                (&self.smtp_host, String::new()),
                (&self.smtp_port, String::new()),
                (&self.jmap_session, String::new()),
            ],
            window,
            cx,
        );
        self.signature
            .update(cx, |field, cx| field.set_value("", window, cx));
    }

    /// Fill with the saved state of an account. The password stays empty —
    /// the core does not hand it out, and empty means unchanged when saving.
    fn fill(&self, account: &AccountSettings, window: &mut Window, cx: &mut App) {
        let connection = &account.connection;
        self.set(
            [
                (&self.label, account.label.clone()),
                (
                    &self.sender_name,
                    account.sender_name.clone().unwrap_or_default(),
                ),
                (&self.address, account.address.clone()),
                (&self.host, connection.host.clone()),
                (&self.port, connection.port.to_string()),
                (&self.username, connection.username.clone()),
                (&self.password, String::new()),
                (
                    &self.smtp_host,
                    connection.smtp_host.clone().unwrap_or_default(),
                ),
                (
                    &self.smtp_port,
                    connection
                        .smtp_port
                        .map(|port| port.to_string())
                        .unwrap_or_default(),
                ),
                (
                    &self.jmap_session,
                    connection.jmap_session.clone().unwrap_or_default(),
                ),
            ],
            window,
            cx,
        );
        let signature = account.signature.clone().unwrap_or_default();
        self.signature
            .update(cx, |field, cx| field.set_value(signature, window, cx));
    }
}

/// What the form contains, as text. Separate from the fields, so that the
/// validation works without a window.
struct Form {
    protocol: MailProtocol,
    /// When reading over IMAP; JMAP is always HTTPS.
    tls_mode: TlsMode,
    label: String,
    sender_name: String,
    address: String,
    host: String,
    port: String,
    username: String,
    password: String,
    smtp_host: String,
    smtp_port: String,
    jmap_session: String,
}

impl Form {
    /// The port if the field is empty: 993 for IMAP, 443 for JMAP.
    fn default_port(protocol: MailProtocol) -> u16 {
        match protocol {
            MailProtocol::Imap => 993,
            MailProtocol::Jmap => 443,
        }
    }

    fn to_draft(&self, auth_method: AuthMethod) -> Result<NewAccount, String> {
        let port: u16 = if self.port.trim().is_empty() {
            Self::default_port(self.protocol)
        } else {
            self.port
                .trim()
                .parse()
                .map_err(|_| mail_texts::not_a_port(self.port.trim()))?
        };
        let smtp_port: Option<u16> = match self.smtp_port.trim() {
            "" => None,
            text => Some(
                text.parse()
                    .map_err(|_| mail_texts::not_an_smtp_port(text))?,
            ),
        };

        if self.address.trim().is_empty() {
            return Err(mail_texts::needs_address().to_owned());
        }
        if self.host.trim().is_empty() {
            return Err(mail_texts::needs_server().to_owned());
        }
        let without_empty = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
        let jmap = self.protocol == MailProtocol::Jmap;

        Ok(NewAccount {
            label: self.label.trim().to_owned(),
            sender_name: without_empty(&self.sender_name),
            address: self.address.trim().to_owned(),
            protocol: self.protocol,
            connection: ConnectionSettings {
                // In the form a password, unless the account already had
                // XOAUTH2: an edit should not silently switch the login.
                auth_method,
                // Set by `settings_draft` if the account has one.
                provider: None,
                host: self.host.trim().to_owned(),
                // The username is usually the address — but not always,
                // hence a field of its own with a prefill.
                username: without_empty(&self.username)
                    .unwrap_or_else(|| self.address.trim().to_owned()),
                port,
                tls_mode: if jmap { TlsMode::Tls } else { self.tls_mode },
                // JMAP sends over HTTP, IMAP accounts over SMTP — the other
                // field is not saved along.
                jmap_session: if jmap {
                    without_empty(&self.jmap_session)
                } else {
                    None
                },
                smtp_host: if jmap {
                    None
                } else {
                    without_empty(&self.smtp_host)
                },
                smtp_port: if jmap { None } else { smtp_port },
            },
            secret: self.password.clone(),
        })
    }
}

/// The settings view. `account_id: None` means: new account.
struct Settings {
    account_id: Option<String>,
    protocol: MailProtocol,
    /// TLS or STARTTLS when reading (IMAP).
    tls_mode: TlsMode,
    auth_method: AuthMethod,
    /// Set for an account that logs in in the browser. The form then does
    /// not show server and password.
    provider: Option<Provider>,
    /// The area chosen in the form, and the one the core has. A new account
    /// starts as private there.
    area: AccountArea,
    saved_area: AccountArea,
    browser: Option<browser_login::BrowserRun>,
    browser_hint: Option<String>,
    /// Currently loading the saved values — then the form is not yet the
    /// account's and must not be saved.
    loading: bool,
    running: bool,
    check_running: bool,
    check: Option<Health>,
    /// The first click on "Entfernen" only asks.
    remove_question: bool,
    hint: Option<String>,
    /// Which page of the settings is open (#11742).
    section: settings::Section,
}

impl Settings {
    fn new(account_id: Option<String>) -> Self {
        Self {
            loading: account_id.is_some(),
            account_id,
            protocol: MailProtocol::Imap,
            tls_mode: TlsMode::Tls,
            auth_method: AuthMethod::Password,
            provider: None,
            area: AccountArea::default(),
            saved_area: AccountArea::default(),
            browser: None,
            browser_hint: None,
            running: false,
            check_running: false,
            check: None,
            remove_question: false,
            hint: None,
            section: settings::Section::Account,
        }
    }

    /// The chosen area if the core has another one: only a choice somebody
    /// made is written.
    fn changed_area(&self) -> Option<AccountArea> {
        (self.area != self.saved_area).then_some(self.area)
    }
}

/// What is read again after sending: the list and the open conversation.
type Reloaded = Result<(Option<list_options::List>, Option<Vec<MessageInfo>>), String>;

/// The open compose form: reply, forward or new mail.
///
/// There is at most one. A second form next to the first would be a window
/// of its own — that comes when someone needs it, not before.
struct ComposeForm {
    account_id: String,
    kind: ComposeKind,
    reference: Option<String>,
    to: Entity<InputState>,
    cc: Entity<InputState>,
    bcc: Entity<InputState>,
    subject: Entity<InputState>,
    /// The text: formatted or "Nur Text" (#11452).
    text: Entity<editor::ComposeField>,
    /// What goes along. Only for display — the files themselves are with the
    /// draft in the core as soon as it exists. They are read when attaching,
    /// not when sending: whoever moves the file afterwards still sends the
    /// one they saw.
    attachments: Vec<AttachmentInfo>,
    draft: drafts::DraftState,
    /// Cc and Bcc only on request, each on its own, like Thunderbird and
    /// Spark. Open from the start when they hold someone (reply all with
    /// copies, a draft): otherwise a recipient would be hidden.
    show_cc: bool,
    show_bcc: bool,
    running: bool,
    /// The account has an HTML signature: the form shows it below the text.
    html_signature: bool,
    /// It goes along with this mail (`DraftContent::with_signature`).
    with_signature: bool,
    /// Proofread, rephrase, and the label of a suggested reply.
    writing: writing_assistant::Writing,
}

impl ComposeForm {
    fn from_template(
        template: ComposeTemplate,
        to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Mailbox>,
    ) -> Self {
        let plain_text = !template.formatted;
        let quote_text = template
            .quote
            .as_ref()
            .map(|quote| introduce_quote(template.kind, quote));
        let text = drafts::prefill(template.signature.as_deref(), quote_text.as_deref());
        // Formatted: the original as a document, one quote level deeper.
        let document = (!plain_text).then(|| match &template.quote {
            Some(quote) => mail_core::compose_document::quote_document(
                template.kind != ComposeKind::Forward,
                template.signature.clone(),
                quote_header(template.kind, quote),
                quote.document.clone(),
            ),
            None => mail_core::compose_document::new_document(template.signature.clone()),
        });
        let content = DraftContent {
            account_id: template.account_id,
            kind: template.kind,
            reference_local_id: template.reference_local_id,
            to: to.unwrap_or_else(|| address_field(&template.to)),
            cc: address_field(&template.cc),
            bcc: String::new(),
            subject: template.subject,
            text,
            with_signature: template.html_signature,
            document,
        };
        // Whoever replies writes right away. Whoever forwards or writes a
        // new mail must first say to whom.
        let text_first = matches!(template.kind, ComposeKind::Reply | ComposeKind::ReplyAll);
        Self::build(
            content,
            template.attachments,
            Vec::new(),
            drafts::DraftState::new(template.draft_id),
            text_first,
            window,
            cx,
        )
    }

    /// Continue writing a draft. If a recipient is already there, it goes on
    /// in the text.
    fn from_draft(draft: mail_core::Draft, window: &mut Window, cx: &mut Context<Mailbox>) -> Self {
        let state = drafts::DraftState::off(&draft);
        let text_first = !draft.content.to.trim().is_empty();
        Self::build(
            draft.content,
            draft.attachments,
            draft.images,
            state,
            text_first,
            window,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        content: DraftContent,
        attachments: Vec<AttachmentInfo>,
        images: Vec<mail_core::ComposeImage>,
        draft: drafts::DraftState,
        text_first: bool,
        window: &mut Window,
        cx: &mut Context<Mailbox>,
    ) -> Self {
        let field = |value: String,
                     placeholder: &'static str,
                     window: &mut Window,
                     cx: &mut Context<Mailbox>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let kind = content.kind;
        let show_cc = !content.cc.is_empty();
        let show_bcc = !content.bcc.is_empty();
        let with_signature = content.with_signature;
        let to = field(content.to, mail_texts::recipients_placeholder(), window, cx);
        let cc = field(content.cc, "", window, cx);
        let bcc = field(content.bcc, mail_texts::bcc_placeholder(), window, cx);
        let subject = field(content.subject, "", window, cx);
        // The cursor is at the start — above signature and quote, where one
        // starts writing. Without a document it is a draft in "Nur Text" (or
        // from before #11452).
        let plain_text = content.document.is_none();
        let document = content
            .document
            .unwrap_or_else(|| mail_core::ComposeDocument::from_plain_text(&content.text));
        let text = cx.new(|cx| editor::ComposeField::new(document, images, plain_text, window, cx));
        // The signature stands where it goes out: between the own text and
        // the quote (#11800). A reply opens with the quote folded, as in
        // Gmail; a forward shows what it forwards.
        let mailbox = cx.entity();
        let buttons = cx.new(|cx| writing_assistant::WritingButtons::new(&mailbox, cx));
        let panel = cx.new(|cx| writing_assistant::WritingPanel::new(&mailbox, cx));
        let room = cx.new(|cx| signature::SignaturePlace::new(mailbox, cx));
        let fold = matches!(kind, ComposeKind::Reply | ComposeKind::ReplyAll);
        text.update(cx, |field, cx| {
            field.set_boundary_slot(Some(room.into()), cx);
            field.set_assistant_slots(buttons.into(), panel.into(), cx);
            field.fold_quote(fold, cx);
        });
        if text_first {
            let focus_handle = text.read(cx).focus_handle(cx);
            window.focus(&focus_handle, cx);
        } else {
            to.update(cx, |field, cx| field.focus(window, cx));
        }

        let mut compose_form = Self {
            account_id: content.account_id,
            kind: content.kind,
            reference: content.reference_local_id,
            show_cc,
            show_bcc,
            to,
            cc,
            bcc,
            subject,
            text,
            attachments,
            draft,
            running: false,
            // Settled as soon as the account's signature is read
            // (`load_signature`); a draft with a signature shows it at once.
            html_signature: with_signature,
            with_signature,
            writing: Default::default(),
        };
        compose_form.watch(window, cx);
        compose_form
    }
}

/// Reads the chosen files. Whatever is too large is not even read — a 4 GB
/// file should not end up in memory only to be rejected then.
fn read_files(paths: &[PathBuf]) -> (Vec<DraftFile>, Vec<String>) {
    let mut files = Vec::new();
    let mut error = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| mail_texts::attachment().to_owned());
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > mail_core::MAX_ATTACHMENTS {
            error.push(mail_texts::attachment_too_big_to_send(
                &name,
                size_readable(size),
                mail_core::MAX_ATTACHMENTS / (1024 * 1024),
            ));
            continue;
        }
        match std::fs::read(path) {
            Ok(content) => files.push(DraftFile {
                file_name: name,
                // The core guesses the type from the extension — one place
                // for all three UIs.
                media_type: None,
                content,
            }),
            Err(reason) => error.push(mail_texts::attach_file_unreadable(&name, reason)),
        }
    }
    (files, error)
}

/// Addresses as one would type them into a field.
fn address_field(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(address_readable)
        .collect::<Vec<_>>()
        .join(", ")
}

fn address_readable(address: &Address) -> String {
    match &address.name {
        Some(name) if !name.trim().is_empty() && name != &address.address => {
            // A comma in the name would split the field at the wrong place.
            if name.contains(',') {
                format!("\"{name}\" <{}>", address.address)
            } else {
                format!("{name} <{}>", address.address)
            }
        }
        _ => address.address.clone(),
    }
}

/// The line above the quote together with the quote, for "Nur Text".
fn introduce_quote(kind: ComposeKind, quote: &mail_core::Quote) -> String {
    format!("{}\n{}", quote_header(kind, quote), quote.text)
}

/// The line above the quote. The UI formats the date, not the core — see
/// `mail_core::Quote`.
fn quote_header(kind: ComposeKind, quote: &mail_core::Quote) -> String {
    use chrono::{Local, TimeZone};
    let date = Local
        .timestamp_millis_opt(quote.sent_at)
        .single()
        .map(|time| time.format(mail_texts::date_pattern_quote()).to_string())
        .unwrap_or_default();
    match kind {
        ComposeKind::Forward => {
            let mut header = [
                mail_texts::forward_header().to_owned(),
                mail_texts::forward_from(address_readable(&quote.from)),
                mail_texts::forward_date(&date),
                mail_texts::forward_subject(&quote.subject),
                mail_texts::forward_to(address_field(&quote.to)),
            ]
            .join("\n");
            header.push('\n');
            if !quote.cc.is_empty() {
                header.push_str(&mail_texts::forward_cc(address_field(&quote.cc)));
                header.push('\n');
            }
            header
        }
        _ => mail_texts::quote_attribution(&date, address_readable(&quote.from)),
    }
}

/// The original view of a message: requested, drawn, located.
struct Original {
    /// What it was last requested for: width, scale, number of images, dark
    /// UI. If one of them changes, it is drawn again.
    requested: (f32, f32, usize, bool),
    /// When first requested — for the measurement "until visible".
    since: Instant,
    drawn: Option<Drawn>,
    /// Where the rendering last stood on the screen. A click comes in window
    /// coordinates; the hit test needs them relative to the mail.
    surface: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// What was already meant to be fetched once. An image that does not
    /// come (404, broken) is missing again after every redraw — without this
    /// list it would be requested anew each time, and for a tracking pixel
    /// that would mean: a new read receipt each time.
    tried: HashSet<String>,
    /// What was last under the mouse pointer (pointer shape, link target).
    pointer: mail_html::HitTarget,
    /// Horizontal scroll when the mail is wider than the column (#11530).
    role: ScrollHandle,
}

impl Original {
    /// Is the drawing wider than the column it was ordered for? Then the
    /// mail scrolls horizontally.
    fn too_wide(&self) -> bool {
        let column = self.requested.0;
        column >= 1.0
            && self
                .drawn
                .as_ref()
                .is_some_and(|drawn| drawn.width > column + 0.5)
    }

    /// This is how far the mail is scrolled horizontally (points, ≥ 0).
    fn scrolled(&self) -> f32 {
        if self.too_wide() {
            -f32::from(self.role.offset().x)
        } else {
            0.0
        }
    }
}

struct Drawn {
    height: f32,
    /// Logical width of the drawing: the column, or more if the mail is
    /// wider.
    width: f32,
    /// Top edge, width, height (logical) and the image of each tile.
    tiles: Vec<(f32, f32, f32, Arc<RenderImage>)>,
    /// What the HTML wanted to load and did not get.
    missing_sources: Vec<String>,
    /// Color at the bottom left of the last strip, as `0xRRGGBB`: the
    /// background the mail ends on. The surface below is filled with it.
    reason: Option<u32>,
}

struct Mailbox {
    runtime: tokio::runtime::Handle,
    core: Option<Arc<Core>>,
    /// Counts the browser logins started (`BrowserRun::index`).
    browser_runs: u64,
    accounts: Vec<AccountInfo>,
    selected_account: Option<String>,
    /// The folders of the selected account; those of the others:
    /// `other_accounts`.
    folder: Vec<FolderInfo>,
    other_accounts: sidebar_collapse::OtherAccounts,
    /// Which accounts are syncing at the press of a button, and which failed
    /// (`account_sync.rs`).
    account_syncs: account_sync::AccountSyncs,
    /// Which accounts in the sidebar are open (`sidebar_collapse.rs`).
    sidebar_collapse: sidebar_collapse::CollapseState,
    selected_folder: Option<String>,
    threads: Vec<ThreadSummary>,
    selected_thread: Option<String>,
    messages: Vec<MessageInfo>,
    thread_loading: bool,
    compose: Option<ComposeForm>,
    /// Which messages of the open conversation are expanded. Older ones are
    /// collapsed to one row — a timeline with twelve mails should not be
    /// twelve screens long.
    expanded: HashSet<String>,
    /// Messages whose quotes are shown.
    quotes_open: HashSet<String>,
    /// Messages whose quoted history is shown. It is hidden only where the
    /// core has found it in the conversation (`thread.rs`).
    history_open: HashSet<String>,
    /// Messages whose repeated signature is shown in full.
    signature_open: HashSet<String>,
    /// Messages whose view panel is open: images, signature, history, plain
    /// view (#12048).
    view_panel_open: HashSet<String>,
    /// Older read messages are bundled as "N ältere" until someone opens
    /// the bundle.
    bundle_open: bool,
    /// Which way the conversation runs, oldest or newest on top (#11775).
    time_order: timeline::TimeOrder,
    language_choice: language_choice::LanguageChoice,
    /// Scrolling of the reading view: on opening, to where one reads on
    /// (`timeline::scroll_target_for`).
    timeline_scroll: ScrollHandle,
    /// Where the reading view scrolls to (child of the column), until
    /// someone scrolls or clicks themselves. It is requested again on every
    /// draw: the originals only grow once Blitz has drawn them, and before
    /// that one could not scroll far enough.
    scroll_target: Option<usize>,
    /// "Gesendet" waits for the end of the first inbox sync. Both share one
    /// IMAP connection; if "Gesendet" went first, the inbox would arrive
    /// twice as late (measured in
    /// `mail-core/tests/sent_against_greenmail.rs`).
    sent_due: bool,
    /// The folded versions as a document for the plain view, per message:
    /// without history, without history and signature. Broken down once on
    /// arrival, not on every draw.
    folded: HashMap<String, (Option<MailDocument>, Option<MailDocument>)>,
    /// Loaded images, per message and source.
    images: HashMap<(String, String), Arc<Image>>,
    /// Messages whose remote images may load: clicked, or the sender is
    /// allowed.
    remote_images: HashSet<String>,
    /// Senders whose images load without asking (`remote_content.rs`).
    remote_content_permissions: remote_content::RemoteContentPermissions,
    /// A clicked link waiting for confirmation.
    link_question: Option<link::Prompt>,
    /// "Papierkorb leeren": the button, the question, the progress.
    empty_trash: empty_trash::EmptyTrash,
    /// The original view in which text is currently selected.
    selection_original: Option<String>,
    /// A mouse press in an original view, as long as it lasts.
    drag: Option<text_selection::Drag>,
    /// What else belongs to selecting in the conversation.
    selecting: text_selection::Selecting,
    /// The target of the link under the mouse pointer, shown at the bottom.
    pointer_target: Option<String>,
    /// HTML mails in the original view (Blitz, as the sender meant them).
    /// Off: the plain view from the flat document.
    original_view: bool,
    /// Draws the original view on its own thread.
    painter: mail_html::Renderer,
    /// Drawn original views, per message.
    originals: HashMap<String, Original>,
    loading: bool,
    fields: Fields,
    /// The signature part of the settings (#11448).
    signature_form: signature::SignatureForm,
    signatures: signature::Signatures,
    /// Open when the settings are shown. They then replace the conversation
    /// list and the reading column.
    settings: Option<Settings>,
    hint: Option<String>,
    /// Light, dark or like the system.
    color_mode: ColorMode,
    color_scheme: ColorScheme,
    /// The font for mails without a font of their own (`mail_font.rs`).
    mail_font: mail_html::DefaultFont,
    /// The widths of the folder sidebar and the list (`pane_widths.rs`),
    /// plus the window width `render` last measured, and whether a divider
    /// is being dragged right now.
    pane_widths: pane_widths::PaneWidths,
    window_width: f32,
    drags: bool,
    /// The font choice of the settings, created on first opening (the list
    /// of fonts needs a scan), with its subscription.
    font_choice: Option<(Entity<mail_font::FontChoice>, Subscription)>,
    /// System notification for new mail, on or off.
    notifications: notification::Notifications,
    /// The mailbox assistant: settings page and what the core said about
    /// source and consents (`assistant_settings.rs`).
    assistant: assistant_settings::AssistantSettings,
    /// "Zusammenfassen" per conversation, only in memory (`assistant.rs`).
    summaries: assistant::Summaries,
    /// Suggested replies that run or wait to be opened.
    reply_suggestions: assistant::ReplySuggestions,
    folder_suggestions: assistant::FolderSuggestions,
    /// Suggested folders for several conversations (`folder_review.rs`).
    folder_review: Option<folder_review::FolderReview>,
    /// New mail that is about to notify, and shown notifications for the
    /// click (`notification.rs`).
    mail_notifications: notification::MailNotifications,
    /// The timer after which waiting mail notifies.
    _notify_timer: Option<Task<()>>,
    /// Listens to the window's appearance — only takes effect with
    /// "Wie das System".
    _appearance: Subscription,
    /// Keeps the selected account fresh without a click (bell and tick in
    /// the core). Replaced when another account is selected; the old one
    /// ends by itself then.
    watching: Option<Arc<mail_core::Watch>>,
    /// Filter and sorting of the conversation list (`list_options.rs`).
    list_options: list_options::ListOptions,
    /// Scrolling of the conversation list. Saved so that new mail at the top
    /// does not push away the rows one is looking at.
    list_scroll: UniformListScrollHandle,
    /// When the window comes to the front again, it syncs at once instead of
    /// waiting for the next tick.
    _window_active: Subscription,
    /// Counts how often the open conversation was read or a seen flag was
    /// set. An answer from the core that belongs to an older state must not
    /// overwrite the newer one.
    thread_state: u64,
    /// While the conversation was still loading, mail came into its folder:
    /// reload once afterwards.
    thread_again: bool,
    /// Scrolling of the hit list, saved for the same reason as
    /// `list_scroll`.
    hits_scroll: UniformListScrollHandle,
    /// The search field above the conversation list.
    search_field: Entity<InputState>,
    /// Set as long as something is in the search field: then the list shows
    /// hits instead of the folder.
    search_result: Option<SearchResult>,
    /// The input currently being searched for on the server — while set,
    /// it stands in place of the button "Suche auf dem Server …".
    server_search: Option<String>,
    /// The folder the open conversation comes from. Usually the selected
    /// one; a search hit can come from any folder of the account.
    thread_folder: Option<String>,
    /// The focus of the window itself, so that Ctrl+F, "/" and Esc also
    /// arrive when no field has the focus.
    focus_handle: FocusHandle,
    _search: Subscription,
    /// Selection, dragging, undo, snooze (`drag.rs`).
    filing: drag::Drag,
    /// All, private or business: which accounts and lists are shown
    /// (`area_switch.rs`).
    area: mail_tasks::AreaFilter,
    /// Mail or tasks (`module_rail.rs`), and the tasks (`tasks_view.rs`).
    #[cfg(unix)]
    module: module_rail::AppModule,
    #[cfg(unix)]
    tasks: Entity<tasks_view::TasksView>,
}

impl Mailbox {
    fn new(runtime: tokio::runtime::Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (notifications_in, notices) = tokio::sync::mpsc::unbounded_channel();
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(notifications_in)),
        );

        // Without a core there is no app — but a window with the reason is
        // better than a crash at startup where nobody sees the notice.
        let (core, hint) = match core {
            Ok(core) => {
                #[cfg(feature = "test-support")]
                browser_login::test_provider(&core);
                (Some(core), None)
            }
            Err(error) => (None, Some(error.to_string())),
        };

        let search_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mail_texts::search_placeholder(shortcut!("F")))
        });
        let search = cx.subscribe_in(&search_field, window, |this, _field, event, window, cx| {
            match event {
                InputEvent::Change => this.run_search(window, cx),
                // Enter means: on the server too. Only then, not per key —
                // with IMAP that is one command per folder.
                InputEvent::PressEnter { .. } => this.search_on_server(window, cx),
                _ => {}
            }
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        // A field can vanish with the focus in it, e.g. when the Wabe stops.
        // Without a focus no shortcut would arrive any more.
        cx.on_focus_lost(window, |this, window, cx| {
            window.focus(&this.focus_handle, cx)
        })
        .detach();

        let area = area_switch::read_from(&area_switch::file(&data_dir()));
        #[cfg(unix)]
        let tasks = cx.new(|cx| {
            tasks_view::TasksView::new(mail_tasks::link::own_socket(), area, window, cx)
        });
        #[cfg(unix)]
        cx.subscribe_in(&tasks, window, |this, _, event, window, cx| match event {
            tasks_view::TasksEvent::AreaChosen(filter) => this.choose_area(*filter, window, cx),
            tasks_view::TasksEvent::OpenSettings => {
                let account = this.selected_account.clone();
                this.open_settings(account, window, cx);
            }
        })
        .detach();

        let mut mailbox = Self {
            runtime,
            core,
            browser_runs: 0,
            accounts: Vec::new(),
            selected_account: None,
            folder: Vec::new(),
            other_accounts: Default::default(),
            account_syncs: Default::default(),
            sidebar_collapse: sidebar_collapse::CollapseState::read_from(
                &sidebar_collapse::CollapseState::file(&data_dir()),
            ),
            selected_folder: None,
            threads: Vec::new(),
            selected_thread: None,
            messages: Vec::new(),
            thread_loading: false,
            compose: None,
            expanded: HashSet::new(),
            quotes_open: HashSet::new(),
            history_open: HashSet::new(),
            signature_open: HashSet::new(),
            view_panel_open: HashSet::new(),
            bundle_open: false,
            time_order: timeline::TimeOrder::read_from(&timeline::TimeOrder::file(&data_dir())),
            language_choice: language_choice::LanguageChoice::read_from(
                &language_choice::LanguageChoice::file(&data_dir()),
            ),
            timeline_scroll: ScrollHandle::new(),
            scroll_target: None,
            sent_due: false,
            folded: HashMap::new(),
            images: HashMap::new(),
            remote_images: HashSet::new(),
            remote_content_permissions: Default::default(),
            link_question: None,
            empty_trash: Default::default(),
            selection_original: None,
            selecting: Default::default(),
            drag: None,
            pointer_target: None,
            original_view: true,
            painter: mail_html::Renderer::spawn(),
            originals: HashMap::new(),
            loading: false,
            fields: Fields::new(window, cx),
            signature_form: signature::SignatureForm::new(window, cx),
            signatures: signature::Signatures::default(),
            settings: None,
            hint,
            color_mode: ColorMode::stored(),
            color_scheme: ColorScheme::read_from(&ColorScheme::file(&data_dir())),
            mail_font: mail_font::read_from(&mail_font::file(&data_dir())),
            pane_widths: pane_widths::read_from(&pane_widths::file(&data_dir())),
            window_width: f32::from(window.viewport_size().width),
            drags: false,
            font_choice: None,
            notifications: notification::Notifications::read_from(
                &notification::Notifications::file(&data_dir()),
            ),
            assistant: assistant_settings::AssistantSettings::new(window, cx),
            summaries: Default::default(),
            reply_suggestions: Default::default(),
            folder_suggestions: Default::default(),
            folder_review: None,
            mail_notifications: Default::default(),
            _notify_timer: None,
            _appearance: cx.observe_window_appearance(window, |this, window, cx| {
                // The window reports even without a real change (several
                // times at startup). Colors are only redone when something
                // changes.
                let mode = this.color_mode.resolved(window.appearance());
                if this.color_mode == ColorMode::System && cx.theme().mode != mode {
                    tracing::info!(?mode, "system changes the appearance");
                    this.color_scheme.apply(mode, cx);
                }
            }),
            watching: None,
            list_scroll: UniformListScrollHandle::new(),
            _window_active: cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    // Whoever looks sees the new mail in the list.
                    this.mail_notifications.discard();
                    // Try again what did not come without network.
                    this.load_other_accounts(window, cx);
                }
                if window.is_window_active()
                    && let Some(watching) = &this.watching
                {
                    watching.nudge();
                }
            }),
            thread_state: 0,
            thread_again: false,
            hits_scroll: UniformListScrollHandle::new(),
            search_field,
            search_result: None,
            server_search: None,
            thread_folder: None,
            list_options: Default::default(),
            focus_handle,
            _search: search,
            filing: Default::default(),
            area,
            #[cfg(unix)]
            module: module_rail::AppModule::read_from(&module_rail::AppModule::file(&data_dir())),
            #[cfg(unix)]
            tasks,
        };
        let itself = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            itself
                .update(cx, |this, cx| this.close_window(cx))
                .unwrap_or(true)
        });
        mailbox.listen_for_notifications(notices, window, cx);
        Self::answer_notification(window, cx);
        // At startup there was no window yet; on Linux its appearance is
        // the more reliable one (gpui-kit #104).
        if mailbox.color_mode == ColorMode::System {
            let mode = mailbox.color_mode.resolved(window.appearance());
            mailbox.color_scheme.apply(mode, cx);
        }
        mailbox.load_accounts(window, cx);
        mailbox.rebuild_search();
        mailbox
    }

    /// Fills in, in the background, what is missing from the search index —
    /// on devices with mail from before the index everything once, otherwise
    /// nothing.
    ///
    /// In batches, each batch committed on its own: if the app is quit
    /// midway, the next start continues with the rest. The UI does not wait
    /// for it; until then the search finds what is still missing only by
    /// subject and sender.
    fn rebuild_search(&self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.runtime.spawn(async move {
            let begin = Instant::now();
            let mut total = 0u64;
            loop {
                match core.fill_in_search(REBUILD_STACK).await {
                    Ok(0) => break,
                    Ok(count) => total += u64::from(count),
                    Err(error) => {
                        tracing::warn!(%error, "search index: rebuild aborted");
                        return;
                    }
                }
                // Free the database between two batches — the list and
                // reading should not queue behind the rebuild.
                tokio::task::yield_now().await;
            }
            if total > 0 {
                tracing::info!(
                    count = total,
                    ms = begin.elapsed().as_millis() as u64,
                    "search index filled in"
                );
            }
        });
    }

    /// Searches the selected account for what is in the search field. On
    /// every keystroke — searching the local store takes milliseconds.
    /// Answers come back in any order; only the one that matches the current
    /// input counts.
    fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.search_field.read(cx).value().to_string();
        let (Some(core), Some(account)) = (self.core.clone(), self.selected_account.clone()) else {
            return;
        };
        if input.trim().is_empty() {
            self.search_result = None;
            cx.notify();
            return;
        }
        self.in_core(
            window,
            cx,
            async move { core.search(account, input, SEARCH_HITS).await },
            |this, result, _window, cx| match result {
                Ok(result) => {
                    // The server's answer to the same input is already
                    // there: the local one knows less.
                    let already_on_server = this.search_result.as_ref().is_some_and(|existing| {
                        !existing.local_only && existing.query == result.query
                    });
                    if !already_on_server
                        && this.search_field.read(cx).value().as_ref() == result.query.as_str()
                    {
                        // A different input is a different list: from the top.
                        this.hits_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.0), px(0.0)));
                        this.search_result = Some(result);
                        cx.notify();
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "search failed");
                    this.hint = Some(error.to_string());
                }
            },
        );
    }

    /// "Auch auf dem Server suchen": finds what is not stored here, and
    /// stores it. The answer comes through the same hit list; it only counts
    /// if the field still holds the same input.
    fn search_on_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.search_field.read(cx).value().to_string();
        let (Some(core), Some(account)) = (self.core.clone(), self.selected_account.clone()) else {
            return;
        };
        if input.trim().is_empty() || self.server_search.as_deref() == Some(input.as_str()) {
            return;
        }
        self.server_search = Some(input.clone());
        cx.notify();
        self.in_core(
            window,
            cx,
            async move { core.search_on_server(account, input, SEARCH_HITS).await },
            |this, result, _window, cx| {
                let valid = |this: &Self, query: &str, cx: &mut Context<Self>| {
                    this.search_field.read(cx).value().as_ref() == query
                };
                match result {
                    Ok(result) => {
                        if this.server_search.as_deref() == Some(result.query.as_str()) {
                            this.server_search = None;
                        }
                        if valid(this, &result.query, cx) {
                            tracing::info!(
                                hits = result.hits.len(),
                                not_searched = result.not_searched_folders.len(),
                                "search on the server"
                            );
                            let old_result = this
                                .search_result
                                .take()
                                .map(|old_result| old_result.hits)
                                .unwrap_or_default();
                            let mut result = result;
                            result.hits = merge_hits(&old_result, result.hits);
                            this.search_result = Some(result);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "search on the server failed");
                        this.server_search = None;
                        this.hint = Some(mail_texts::server_search_failed(error));
                    }
                }
                cx.notify();
            },
        );
    }

    /// The same search again, quietly, because the stored mail has changed.
    /// New hits are added by their date, vanished ones drop out, the others
    /// stay where they are — and what one is looking at does not slide away.
    fn reload_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(account), Some(query)) = (
            self.core.clone(),
            self.selected_account.clone(),
            self.search_result
                .as_ref()
                .map(|result| result.query.clone()),
        ) else {
            return;
        };
        let asked = account.clone();
        self.in_core(
            window,
            cx,
            async move { core.search(account, query, SEARCH_HITS).await },
            move |this, result, _window, cx| {
                let mut new = match result {
                    Ok(new) => new,
                    Err(error) => {
                        tracing::warn!(%error, "search not caught up");
                        return;
                    }
                };
                // Typed on meanwhile, search closed or another account?
                if this.selected_account.as_deref() != Some(asked.as_str())
                    || this.search_field.read(cx).value().as_ref() != new.query.as_str()
                {
                    return;
                }
                let Some(old_result) = this.search_result.take() else {
                    return;
                };
                // If the server was already searched, it stays that way: the
                // finds the local index does not match (partial word, body
                // missing) would otherwise drop out again at the next sync.
                if !old_result.local_only {
                    let missing: Vec<SearchHit> = old_result
                        .hits
                        .iter()
                        .filter(|hits| !new.hits.iter().any(|n| same_hit(hits, n)))
                        .cloned()
                        .collect();
                    new.hits.extend(missing);
                    new.local_only = false;
                    new.not_searched_folders = old_result.not_searched_folders.clone();
                }
                new.hits = merge_hits(&old_result.hits, new.hits);
                tracing::info!(count = new.hits.len(), "search caught up");
                this.hits_without_shifting(&old_result.hits, &new.hits);
                this.search_result = Some(new);
                cx.notify();
            },
        );
    }

    /// Keeps the topmost visible hit at its position on the screen. At the
    /// very top it stays at the top, as in the conversation list.
    fn hits_without_shifting(&self, old_result: &[SearchHit], new: &[SearchHit]) {
        let status = self.hits_scroll.0.borrow();
        let offset = status.base_handle.offset();
        if old_result.is_empty() || offset.y >= px(0.0) {
            return;
        }
        let Some(size) = status.last_item_size else {
            return;
        };
        let line_height = size.contents.height / old_result.len() as f32;
        let topmost = (-offset.y / line_height) as usize;
        let moved = rows_moved(old_result, new, topmost);
        if moved != 0 {
            let y = (offset.y - line_height * moved as f32).min(px(0.0));
            status.base_handle.set_offset(point(offset.x, y));
        }
    }

    /// Ctrl+F or "/": into the search field, existing text selected.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() || self.compose.is_some() {
            return;
        }
        self.search_field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    /// Esc: clear the search field, back to the list of the selected folder.
    /// A conversation from another folder closes too — it does not belong to
    /// the list that is now back.
    fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_result.is_none() && self.search_field.read(cx).value().is_empty() {
            return;
        }
        self.search_field
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.search_result = None;
        if self.thread_folder.is_some() && self.thread_folder != self.selected_folder {
            self.back(cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// On or off, at once and for next time. As with the appearance: if
    /// saving fails, the choice applies until the app quits.
    fn choose_notifications(&mut self, on: bool, cx: &mut Context<Self>) {
        self.notifications = notification::Notifications { on };
        if !on {
            self.mail_notifications.discard();
        }
        if let Err(error) = self
            .notifications
            .save_to(&notification::Notifications::file(&data_dir()))
        {
            tracing::warn!(%error, "notifications not saved");
            self.hint = Some(mail_texts::notifications_not_saved(error));
        }
        cx.notify();
    }

    /// New mail shows up as a system notification — only when the window is
    /// not in front (otherwise one sees it in the list) and only when it is
    /// on in the settings. It waits briefly, so that a burst becomes one
    /// notification (`notification::COLLECT`).
    fn new_mail(
        &mut self,
        account_id: String,
        folder_id: String,
        messages: Vec<mail_core::NewMessage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.notifications.on || window.is_window_active() {
            return;
        }
        if self
            .mail_notifications
            .schedule(account_id, folder_id, messages)
        {
            let clock = cx.background_executor().timer(notification::COLLECT);
            self._notify_timer = Some(cx.spawn_in(window, async move |this, cx| {
                clock.await;
                this.update_in(cx, |this, window, cx| this.notify_mail(window, cx))
                    .ok();
            }));
        }
    }

    /// The timer has run out: one notification per account. If the window
    /// came to the front meanwhile, `discard` has already emptied the queue.
    fn notify_mail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._notify_timer = None;
        if !self.notifications.on || window.is_window_active() {
            self.mail_notifications.discard();
            return;
        }
        for (id, notified) in self.mail_notifications.due() {
            let account = if self.accounts.len() > 1 {
                self.accounts
                    .iter()
                    .find(|account| account.id == notified.account_id)
                    .map(|account| account.label.clone())
            } else {
                None
            };
            let (heading, text) = notification::notice(account.as_deref(), &notified.messages);
            tracing::info!(
                count = notified.messages.len(),
                "system notification: new mail"
            );
            cx.show_system_notification(SystemNotification {
                tag: id.into(),
                title: heading.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }

    /// A click on the notification opens what it was about: for one message
    /// the conversation, for several the inbox — and asks to bring the
    /// window to the front. Whether the compositor allows that without fresh
    /// input in the window is its decision (see GPUI `activate`).
    fn answer_notification(window: &mut Window, cx: &mut Context<Self>) {
        let itself = cx.weak_entity();
        let window_handle = window.window_handle();
        cx.on_system_notification_response(move |reply, cx| {
            let itself = itself.clone();
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = itself.update(cx, |this, cx| {
                    this.notification_clicked(&reply.tag, window, cx)
                });
                window.activate_window();
            });
        });
    }

    fn notification_clicked(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(notified) = self.mail_notifications.clicked(id) else {
            tracing::info!(%id, "notification clicked, but no longer known");
            return;
        };
        tracing::info!(count = notified.messages.len(), "notification clicked");
        if self.settings.is_some() {
            self.close_settings(cx);
        }
        #[cfg(unix)]
        self.show_module(module_rail::AppModule::Mail, window, cx);
        self.uncover_account(&notified.account_id, window, cx);
        if self.selected_account.as_deref() != Some(notified.account_id.as_str()) {
            // Another account: selecting it opens its inbox.
            self.collapse_account(&notified.account_id, true, window, cx);
            return self.choose_account(notified.account_id, window, cx);
        }
        if self.selected_folder.as_deref() != Some(notified.folder_id.as_str())
            || self.search_result.is_some()
        {
            self.choose_folder(notified.folder_id.clone(), window, cx);
        }
        if let [one] = notified.messages.as_slice() {
            self.open_thread(notified.folder_id, one.thread_id.clone(), window, cx);
        }
    }

    /// The choice from the settings: apply at once, then save. If it cannot
    /// be saved, it still applies until the app quits — and the hint says
    /// that it is gone afterwards.
    fn choose_color_mode(&mut self, mode: ColorMode, window: &mut Window, cx: &mut Context<Self>) {
        self.color_mode = mode;
        self.color_scheme
            .apply(mode.resolved(window.appearance()), cx);
        if let Err(error) = mode.save() {
            tracing::warn!(%error, "appearance not saved");
            self.hint = Some(mail_texts::appearance_not_saved(error));
        }
        cx.notify();
    }

    /// The language from the settings (#11774): apply at once, then save.
    /// What is drawn anew speaks it; texts kept in fields (placeholders, the
    /// font list) are set again here.
    fn choose_language(
        &mut self,
        choice: language_choice::LanguageChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_choice == choice {
            return;
        }
        self.language_choice = choice;
        choice.apply();
        if let Err(error) = choice.save_to(&language_choice::LanguageChoice::file(&data_dir())) {
            tracing::warn!(%error, "language not saved");
            self.hint = Some(mail_texts::language_not_saved(error));
        }
        self.search_field.update(cx, |field, cx| {
            field.set_placeholder(mail_texts::search_placeholder(shortcut!("F")), window, cx)
        });
        self.font_choice = None;
        self.create_font_choice(window, cx);
        cx.refresh_windows();
    }

    /// The order of a conversation from the settings (#11775): apply at
    /// once, then remember, like the colour mode.
    fn time_order_choose(&mut self, order: timeline::TimeOrder, cx: &mut Context<Self>) {
        if self.time_order == order {
            return;
        }
        self.time_order = order;
        if let Err(error) = order.save_to(&timeline::TimeOrder::file(&data_dir())) {
            tracing::warn!(%error, "time order not saved");
            self.hint = Some(mail_texts::time_order_not_saved(error));
        }
        cx.notify();
    }

    /// The color scheme from the settings (#11628), like the appearance:
    /// apply at once, then save.
    fn choose_color_scheme(
        &mut self,
        schema: ColorScheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color_scheme = schema;
        schema.apply(self.color_mode.resolved(window.appearance()), cx);
        if let Err(error) = schema.save_to(&ColorScheme::file(&data_dir())) {
            tracing::warn!(%error, "color scheme not saved");
            self.hint = Some(mail_texts::color_scheme_not_saved(error));
        }
        cx.notify();
    }

    /// The font choice from the settings (#11585): apply at once — the open
    /// originals are requested again —, then save.
    fn choose_mail_font(&mut self, default: mail_html::DefaultFont, cx: &mut Context<Self>) {
        if self.mail_font == default {
            return;
        }
        self.mail_font = default;
        for original in self.originals.values_mut() {
            original.requested = Default::default();
        }
        if let Err(error) = mail_font::save_to(&self.mail_font, &mail_font::file(&data_dir())) {
            tracing::warn!(%error, "mail font not saved");
            self.hint = Some(mail_texts::mail_font_not_saved(error));
        }
        cx.notify();
    }

    fn create_font_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.font_choice.is_some() {
            return;
        }
        let selection = mail_font::selection(&self.mail_font, window, cx);
        let subscription = cx.subscribe(&selection, |this, _, event, cx| {
            let SelectEvent::Confirm(value) = event;
            let default = mail_html::DefaultFont {
                generic_family: this.mail_font.generic_family,
                font: mail_font::font_from_choice(value.as_ref()),
            };
            this.choose_mail_font(default, cx);
        });
        self.font_choice = Some((selection, subscription));
    }

    /// Reads the core's events on the UI thread. If several come at once
    /// (the watcher often syncs several folders in a row), they are handled
    /// together — a list is read again once, not five times.
    fn listen_for_notifications(
        &mut self,
        mut notices: tokio::sync::mpsc::UnboundedReceiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = notices.recv().await {
                let mut all = vec![first];
                while let Ok(more) = notices.try_recv() {
                    all.push(more);
                }
                if this
                    .update_in(cx, |this, window, cx| this.core_reports(all, window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }

    /// If a sync changed something — whether from the watcher or from our
    /// own folder switch —, the counts, the list, the open conversation and
    /// an open search catch up. Without a change nothing happens: the tick
    /// runs every minute, and a list that is reset every minute flickers.
    fn core_reports(&mut self, events: Vec<Event>, window: &mut Window, cx: &mut Context<Self>) {
        let mut counter: Vec<String> = Vec::new();
        let mut list = false;
        let mut thread = false;
        let mut changed_folders: Vec<String> = Vec::new();
        for event in events {
            if let Event::TrashProgress { .. } = event {
                self.empty_trash.report(&event);
                cx.notify();
            } else if let Event::AccountHealth { account_id, health } = event {
                if let Some(account) = self
                    .accounts
                    .iter_mut()
                    .find(|account| account.id == account_id)
                {
                    account.health = health;
                    cx.notify();
                }
            } else if let Event::NewMail {
                account_id,
                folder_id,
                messages,
            } = event
            {
                self.new_mail(account_id, folder_id, messages, window, cx);
            } else if let Event::Failure { text } = event {
                // E.g. deletes that never reached the server (#2005).
                self.hint = Some(text);
                cx.notify();
            } else if let Event::MoveRefused { text, refused } = event {
                self.move_refused(text, refused, cx);
            } else if let Event::FoldersChanged { account_id } = event {
                self.reread_folders(account_id, window, cx);
            } else if let Event::SyncFinished {
                account_id,
                folder_id,
                changed,
                ..
            } = event
            {
                if self.selected_folder.as_deref() == Some(folder_id.as_str()) {
                    self.list_options.paging.reachable_again();
                    cx.notify();
                }
                if self.account_syncs.synced(&account_id) {
                    cx.notify();
                }
                if !changed {
                    continue;
                }
                let own_model = self.selected_account.as_deref() == Some(account_id.as_str());
                if !counter.contains(&account_id) {
                    counter.push(account_id);
                }
                list |= self.selected_folder.as_deref() == Some(folder_id.as_str());
                thread |= self.thread_folder.as_deref() == Some(folder_id.as_str());
                if own_model && !changed_folders.contains(&folder_id) {
                    changed_folders.push(folder_id);
                }
            }
        }
        for account_id in counter {
            self.refresh_counts(account_id, window, cx);
        }
        if list {
            self.reload_list(window, cx);
        }
        if thread {
            self.reload_thread(window, cx);
        }
        if self.search_result.is_some() && !changed_folders.is_empty() {
            self.reload_search(window, cx);
            self.fetch_texts_for_search(changed_folders, window, cx);
        }
    }

    /// A sync only brings headers. If a new mail matches the open search
    /// only through its text, it is only found once the text is there — so
    /// fetch it and then search again.
    fn fetch_texts_for_search(
        &mut self,
        folder: Vec<String>,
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
                let mut fetched = 0;
                for folder_id in folder {
                    match core.preload(folder_id, PRELOAD).await {
                        Ok(count) => fetched += count,
                        Err(error) => tracing::warn!(%error, "preload failed"),
                    }
                }
                fetched
            },
            |this, fetched, window, cx| {
                if fetched > 0 {
                    this.reload_search(window, cx);
                }
            },
        );
    }

    /// Quietly catch up the open conversation. New messages are added
    /// collapsed and unread; nothing is set as seen along the way. What is
    /// already there stays untouched — expanded cards, quotes, images,
    /// original view, scrolling.
    fn reload_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // If it is still loading, its request may have gone through before
        // the new mail: once more afterwards.
        if self.thread_loading {
            self.thread_again = true;
            return;
        }
        let Some((core, folder_id, thread_id)) = self.thread_reference() else {
            return;
        };
        self.thread_state += 1;
        let state = self.thread_state;
        let asked = (folder_id.clone(), thread_id.clone());
        self.in_core(
            window,
            cx,
            async move { core.thread(folder_id, thread_id).await },
            move |this, result, window, cx| {
                // Closed meanwhile, another conversation, a newer request or
                // a flag set (that one asks again itself).
                let is_open = this
                    .thread_reference()
                    .map(|(_, folder_id, thread_id)| (folder_id, thread_id));
                if this.thread_state != state || is_open != Some(asked) {
                    return;
                }
                let fresh = match result {
                    Ok(fresh) => fresh,
                    Err(error) => {
                        tracing::warn!(%error, "conversation not caught up");
                        return;
                    }
                };
                let before: HashMap<String, Option<mail_core::QuoteFold>> = this
                    .messages
                    .iter()
                    .map(|message| (message.id.clone(), message.quote_fold.clone()))
                    .collect();
                let new_items = catch_up_messages(&mut this.messages, fresh);
                // If a fold has changed, its original is redrawn.
                let changed: Vec<String> = this
                    .messages
                    .iter()
                    .filter(|message| {
                        before
                            .get(&message.id)
                            .is_some_and(|old_result| *old_result != message.quote_fold)
                    })
                    .map(|message| message.id.clone())
                    .collect();
                for id in changed {
                    this.redraw(&id);
                }
                this.folded = folded_documents(&this.messages);
                if !new_items.is_empty() {
                    tracing::info!(count = new_items.len(), "conversation caught up");
                }
                this.load_inline_images(&new_items, window, cx);
                this.fetch_image_state(window, cx);
                cx.notify();
            },
        );
    }

    /// Inline images are inside the mail itself and give nothing away to
    /// anyone: they are fetched right away.
    fn load_inline_images(
        &mut self,
        message_ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inline: Vec<(String, String)> = self
            .messages
            .iter()
            .filter(|message| message_ids.contains(&message.id))
            .flat_map(|message| {
                image_sources(message)
                    .into_iter()
                    .filter(|source| source.starts_with("cid:"))
                    .map(|source| (message.id.clone(), source))
            })
            .collect();
        for (message_id, source) in inline {
            self.load_image(message_id, source, window, cx);
        }
    }

    /// Quietly read the conversation list again from the store: no
    /// "lädt…", no emptied list. The rows are swapped, the list stays the
    /// same — selection (by id) and scroll position stay.
    fn reload_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder)) = (self.core.clone(), self.selected_folder.clone()) else {
            return;
        };
        // If a folder switch is running, it reads the list anyway.
        if self.loading {
            return;
        }
        let request = self.list_request(folder);
        let asked = request.clone();
        self.in_core(
            window,
            cx,
            async move { request.read(&core).await },
            move |this, list, window, cx| {
                if !this.request_is_current(&asked) || this.loading {
                    return;
                }
                if this.request_too_short(&asked) {
                    this.reload_list(window, cx);
                    return;
                }
                match list {
                    Ok(list) => {
                        tracing::info!(count = list.page.rows.len(), "conversation list caught up");
                        this.insert_on_top_without_shifting(&list.page.rows);
                        this.adopt_list(list);
                        cx.notify();
                    }
                    Err(error) => tracing::warn!(%error, "list not caught up"),
                }
            },
        );
    }

    /// If rows are added at the top while one reads further down, the
    /// scrolling moves by exactly those rows: what one was looking at stays.
    /// At the very top it stays at the top — there one wants to see the new
    /// mail.
    fn insert_on_top_without_shifting(&self, new: &[ThreadSummary]) {
        let Some(first_old) = self.threads.first() else {
            return;
        };
        let also = new
            .iter()
            .filter(|row| !self.is_leaving(&row.thread_id))
            .position(|row| row.thread_id == first_old.thread_id)
            .unwrap_or(0);
        let status = self.list_scroll.0.borrow();
        let offset = status.base_handle.offset();
        if also == 0 || offset.y >= px(0.0) || self.threads.is_empty() {
            return;
        }
        status
            .base_handle
            .set_offset(point(offset.x, offset.y - px(LINE_HEIGHT) * also as f32));
    }

    /// Sends work to the core and brings the result back to the UI thread.
    ///
    /// The work runs on the tokio runtime, the waiting in GPUI. If the window
    /// has been closed meanwhile, the result quietly lapses — there is nobody
    /// left to show it to.
    fn in_core<T, F>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let job = self.runtime.spawn(work);
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(value) => done(this, value, window, cx),
                    // A panic in the core does not kill the window — it is
                    // shown like any other error.
                    Err(error) => {
                        tracing::error!(%error, "core task aborted");
                        this.hint = Some(mail_texts::internal_error(error));
                        this.loading = false;
                        this.thread_loading = false;
                        this.account_syncs.aborted();
                        if let Some(compose_form) = this.compose.as_mut() {
                            compose_form.running = false;
                            compose_form.draft.hangs_on = false;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move { core.accounts().await.map_err(|error| error.to_string()) },
            |this, result, window, cx| match result {
                Ok(accounts) => {
                    let only = (accounts.len() == 1 && this.selected_account.is_none())
                        .then(|| accounts[0].id.clone());
                    let none = accounts.is_empty();
                    this.accounts = accounts;
                    if let Some(id) = only {
                        this.choose_account(id, window, cx);
                    }
                    this.settle_area(window, cx);
                    // Without an account there is nothing else to do.
                    if none && this.settings.is_none() {
                        this.open_settings(None, window, cx);
                    }
                    this.sync_other_accounts(window, cx);
                    this.assistant_load(window, cx);
                }
                // Errors are shown, not swallowed. A UI that stays empty on a
                // failure looks like a mailbox without mail.
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    fn choose_account(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_account_with(id, None, window, cx)
    }

    /// Selects an account and opens `target`, or the inbox if none is given.
    fn choose_account_with(
        &mut self,
        id: String,
        target: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.show_account(&id);
        self.folders_aside();
        if self.selected_account.as_ref() != Some(&id) {
            // The folders of the old account may stay visible; none of them
            // is the open one any more.
            self.selected_folder =
                sidebar_collapse::to_open(self.folders_of(&id), target.as_deref());
            self.threads.clear();
            self.filing.selection.clear();
        }
        self.selected_account = Some(id.clone());
        let before = self.selected_folder.clone();
        let asked = id.clone();
        // Hits from the previous account do not belong to the new one.
        self.end_search(window, cx);
        // Make it visible THAT something is running. A folder list over a
        // slow line takes seconds, and a UI that looks unchanged meanwhile
        // seems broken.
        self.loading = true;
        self.hint = None;
        cx.notify();

        self.in_core(
            window,
            cx,
            async move { core.folders(id).await.map_err(|error| error.to_string()) },
            move |this, result, window, cx| match result {
                // Another account selected meanwhile: the list belongs in the
                // sidebar, it may not open anything any more.
                _ if this.selected_account.as_ref() != Some(&asked) => {
                    if let Ok(folder) = result {
                        this.other_accounts
                            .insert(asked, sidebar_collapse::OtherFolders::Ready(folder));
                    }
                }
                Ok(folder) => {
                    tracing::info!(count = folder.len(), "folder list arrived");
                    // Open the inbox right away. Nobody starts a mail program
                    // to click the inbox afterwards. If someone opened a
                    // folder themselves while loading, that stays.
                    let opened_by_itself = this.selected_folder != before;
                    let open = (!opened_by_itself)
                        .then(|| sidebar_collapse::to_open(&folder, target.as_deref()))
                        .flatten();
                    this.folder = folder;
                    this.other_accounts.remove(&asked);
                    if !opened_by_itself {
                        this.loading = false;
                    }
                    if let Some(id) = open {
                        this.sent_due = true;
                        this.choose_folder(id, window, cx);
                    } else {
                        this.sync_sent(window, cx);
                    }
                    this.watch(window, cx);
                }
                Err(reason) => {
                    tracing::warn!(%reason, "folder list failed");
                    this.loading = false;
                    this.hint = Some(reason);
                }
            },
        );
    }

    /// Sync "Gesendet" once in the background: the own replies of a
    /// conversation come from there. After that the watcher keeps it up to
    /// date. An error here only costs the own replies — it is logged, not
    /// shown.
    fn sync_sent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(account)) = (self.core.clone(), self.selected_account.clone()) else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move { core.sync_sent(account).await },
            |_this, result, _window, _cx| {
                if let Err(error) = result {
                    tracing::warn!(%error, "sent folder not synced");
                }
            },
        );
    }

    /// Start the watcher for the selected account. The old one (other
    /// account) ends as soon as it is replaced.
    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(account)) = (self.core.clone(), self.selected_account.clone()) else {
            return;
        };
        self.watching = None;
        let asked = account.clone();
        self.in_core(
            window,
            cx,
            async move { core.watch(account).await },
            move |this, result, _window, _cx| match result {
                Ok(watching) => {
                    // Another account meanwhile? Then this one drops at once.
                    if this.selected_account.as_deref() == Some(asked.as_str()) {
                        watching.show_folder(this.selected_folder.clone());
                        this.watching = Some(watching);
                    }
                }
                Err(error) => tracing::warn!(%error, "watcher not started"),
            },
        );
    }

    fn choose_folder(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if let Some(watching) = &self.watching {
            watching.show_folder(Some(id.clone()));
        }
        // Another folder starts at the top; the scrolling is now saved and
        // would otherwise no longer go away with the emptied list.
        self.list_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(0.0)));
        self.selected_folder = Some(id.clone());
        self.empty_trash.folder_left();
        self.threads.clear();
        self.list_options.new_folder();
        // Whoever clicks a folder wants to see it, not the search.
        self.end_search(window, cx);
        self.loading = true;
        self.hint = None;
        cx.notify();

        // First what is already there: the list from the database takes a
        // millisecond, the sync with the server a tenth of a second to
        // seconds. Whoever waits for the server before showing anything
        // makes every folder switch as slow as the line.
        let from_stock = core.clone();
        let request = self.list_request(id.clone());
        self.in_core(
            window,
            cx,
            {
                let request = request.clone();
                async move { request.read(&from_stock).await }
            },
            {
                let request = request.clone();
                move |this, list, _window, cx| {
                    // Another folder or filter chosen meanwhile? Then this
                    // list no longer belongs on the screen.
                    if !this.request_is_current(&request) {
                        return;
                    }
                    if let Ok(list) = list {
                        tracing::info!(
                            count = list.page.rows.len(),
                            "conversation list from store"
                        );
                        // Empty here does not mean "no mail" but "never synced
                        // yet" — then "lädt…" stays.
                        this.loading = list.page.rows.is_empty();
                        this.adopt_list(list);
                        cx.notify();
                    }
                }
            },
        );

        // Then sync, in the background, and read the list a second time from
        // the database. That way new mail simply shows up.
        let sync_folder = id.clone();
        let asked = request.clone();
        self.in_core(
            window,
            cx,
            async move {
                let sync = core.sync(sync_folder).await.map_err(|f| f.to_string());
                // If the sync failed, still show the list from the database.
                // What arrived last time is more than nothing.
                let list = request.read(&core).await.map_err(|f| f.to_string());
                (sync, list)
            },
            move |this, (sync, list), window, cx| {
                if this.selected_folder.as_deref() != Some(id.as_str()) {
                    return;
                }
                match sync {
                    // The sync brought new mail or reported old mail as
                    // seen — the counts at the folders catch up, and the texts
                    // of the newest mails are preloaded.
                    Ok(_) => {
                        this.refresh_folders(window, cx);
                        this.preload(id.clone(), window, cx);
                    }
                    Err(reason) => {
                        tracing::warn!(%reason, "sync failed");
                        this.hint = Some(reason);
                    }
                }
                // Only now "Gesendet": the inbox is there.
                if std::mem::take(&mut this.sent_due) {
                    this.sync_sent(window, cx);
                }
                this.loading = false;
                match list {
                    // During the sync the list was filtered, sorted or paged
                    // further.
                    Ok(_) if !this.request_is_current(&asked) || this.request_too_short(&asked) => {
                        this.reload_list(window, cx)
                    }
                    Ok(list) => {
                        tracing::info!(count = list.page.rows.len(), "conversation list arrived");
                        this.adopt_list(list);
                    }
                    Err(reason) => {
                        tracing::warn!(%reason, "conversation list failed");
                        this.hint = Some(reason);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Fetch the texts of a folder's newest mails in the background. Whoever
    /// then opens one does not wait for the server. If that fails, nothing
    /// is lost: opening fetches it anyway.
    fn preload(&mut self, folder_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move { core.preload(folder_id, PRELOAD).await },
            |this, result, window, cx| match result {
                Ok(0) => {}
                Ok(count) => {
                    tracing::info!(count, "texts preloaded");
                    // Whom a draft from elsewhere goes to is only in its
                    // text. Likewise the sender avatar of sent mail and of
                    // mails whose name did not arrive with the sync. Do not
                    // ask for the folder's role: without SPECIAL-USE "Sent"
                    // has none.
                    this.reload_list(window, cx);
                }
                Err(error) => tracing::warn!(%error, "preload failed"),
            },
        );
    }

    fn choose_thread(&mut self, thread_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder_id) = self.selected_folder.clone() else {
            return;
        };
        self.open_thread(folder_id, thread_id, window, cx);
    }

    /// Opens a conversation from a given folder — for search hits, which can
    /// come from any folder of the account.
    fn open_thread(
        &mut self,
        folder_id: String,
        thread_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        // An open form stands where the conversation should appear. It goes
        // into the drafts; only while sending does it stay.
        if self.row_is_form(&thread_id) || !self.close_compose(window, cx) {
            return;
        }
        if self.is_drafts(&folder_id) {
            return self.open_draft(core, folder_id, thread_id, window, cx);
        }
        self.folder_review_hide();
        self.thread_folder = Some(folder_id.clone());
        self.selected_thread = Some(thread_id.clone());
        self.messages.clear();
        self.expanded.clear();
        self.quotes_open.clear();
        self.history_open.clear();
        self.signature_open.clear();
        self.view_panel_open.clear();
        self.bundle_open = false;
        self.scroll_target = None;
        self.folded.clear();
        self.images.clear();
        self.remote_images.clear();
        self.clear_image_state();
        self.link_question = None;
        self.selection_original = None;
        self.selecting = Default::default();
        self.drag = None;
        self.pointer_target = None;
        self.thread_loading = true;
        // Whatever is still on its way belongs to the previous state.
        self.thread_state += 1;
        self.thread_again = false;
        self.hint = None;
        cx.notify();
        tracing::info!(%thread_id, "conversation requested");

        self.in_core(
            window,
            cx,
            async move {
                core.thread(folder_id, thread_id)
                    .await
                    .map_err(|error| error.to_string())
            },
            Self::thread_ready,
        );
    }

    fn thread_ready(
        &mut self,
        result: Result<Vec<MessageInfo>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.thread_loading = false;
        match result {
            Ok(messages) => {
                tracing::info!(count = messages.len(), "conversation arrived");
                self.expanded = timeline::open_on_opening(&messages, &self.expanded);
                // Scroll to where one reads on. Child 0 of the column is the
                // subject, the items come after it.
                let bundled = (!self.bundle_open)
                    .then(|| bundle(&messages, &self.expanded))
                    .flatten();
                let items = timeline::items(&messages, bundled, self.time_order);
                self.scroll_target =
                    timeline::scroll_target_for(&messages, &items).map(|target| target + 1);
                self.folded = folded_documents(&messages);
                let all: Vec<String> = messages.iter().map(|n| n.id.clone()).collect();
                let unread_ids: Vec<String> = messages
                    .iter()
                    .filter(|message| message.unread)
                    .map(|message| message.id.clone())
                    .collect();
                self.messages = messages;
                self.load_inline_images(&all, window, cx);
                self.fetch_image_state(window, cx);

                // Opened means seen — but only what was unread before.
                // Otherwise every opening puts a needless job in the queue.
                // And only what arrived here: if something was added since
                // the request, nobody has seen it.
                self.messages_seen(unread_ids, window, cx);
                if std::mem::take(&mut self.thread_again) {
                    self.reload_thread(window, cx);
                }
            }
            Err(reason) => {
                tracing::warn!(%reason, "conversation failed");
                self.hint = Some(reason);
            }
        }
    }

    fn current_line(&self) -> Option<&ThreadSummary> {
        let id = self.selected_thread.as_deref()?;
        // From the list if it comes from the selected folder and is listed
        // there; otherwise from the search hits — the list only shows the
        // newest conversations, a hit can be older.
        let in_list = (self.thread_folder.is_none() || self.thread_folder == self.selected_folder)
            .then(|| self.threads.iter().find(|row| row.thread_id == id))
            .flatten();
        in_list
            .or_else(|| self.search_hit_open().map(|hits| &hits.row))
            .or_else(|| {
                self.list_options
                    .outside
                    .as_ref()
                    .filter(|row| row.thread_id == id)
            })
    }

    /// The subject of the open conversation. If its row drops out of the
    /// list and the hits (deleted or moved elsewhere), the text stays —
    /// then with a heading too.
    fn thread_subject(&self) -> Option<&str> {
        self.current_line()
            .map(|row| row.subject.as_str())
            .or_else(|| self.messages.last().map(|n| n.subject.as_str()))
    }

    /// The search hit whose conversation is open.
    fn search_hit_open(&self) -> Option<&SearchHit> {
        let id = self.selected_thread.as_deref()?;
        let folder = self.thread_folder.as_deref()?;
        self.search_result
            .as_ref()?
            .hits
            .iter()
            .find(|hits| hits.row.thread_id == id && hits.folder_id == folder)
    }

    /// The rows of a conversation in the list AND the search hits — a flag
    /// one sets should be right in both places at once.
    fn rows_of(&mut self, folder_id: &str, thread_id: &str) -> Vec<&mut ThreadSummary> {
        let in_list = self.selected_folder.as_deref() == Some(folder_id);
        let mut rows: Vec<&mut ThreadSummary> = Vec::new();
        if in_list {
            rows.extend(
                self.threads
                    .iter_mut()
                    .filter(|row| row.thread_id == thread_id),
            );
            rows.extend(
                self.list_options
                    .outside
                    .iter_mut()
                    .filter(|row| row.thread_id == thread_id),
            );
        }
        if let Some(result) = self.search_result.as_mut() {
            rows.extend(
                result
                    .hits
                    .iter_mut()
                    .filter(|hits| hits.folder_id == folder_id && hits.row.thread_id == thread_id)
                    .map(|hits| &mut hits.row),
            );
        }
        rows
    }

    /// Core, folder and conversation — every action on an opened
    /// conversation needs these three.
    fn thread_reference(&self) -> Option<(Arc<Core>, String, String)> {
        Some((
            self.core.clone()?,
            self.thread_folder
                .clone()
                .or_else(|| self.selected_folder.clone())?,
            self.selected_thread.clone()?,
        ))
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.selected_thread = None;
        self.thread_folder = None;
        self.thread_loading = false;
        self.messages.clear();
        cx.notify();
    }

    /// Opens the compose form. Without a reference a new mail from the
    /// selected account, with a reference a reply to or forward of that
    /// message.
    fn open_compose(
        &mut self,
        kind: ComposeKind,
        reference: Option<String>,
        to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account_id) = self.selected_account.clone() else {
            self.hint = Some(mail_texts::pick_mailbox_first().to_owned());
            cx.notify();
            return;
        };
        self.open_compose_for(account_id, kind, reference, to, |_, _, _| {}, window, cx);
    }

    /// Opens the compose form for `account_id`. `then` runs on the form as
    /// soon as it stands.
    #[allow(clippy::too_many_arguments)]
    fn open_compose_for(
        &mut self,
        account_id: String,
        kind: ComposeKind,
        reference: Option<String>,
        to: Option<String>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if !self.close_compose(window, cx) {
            return;
        }
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move {
                core.compose_template(account_id, kind, reference)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| match result {
                Ok(template) => {
                    // A second click while the template was on its way.
                    if this.close_compose(window, cx) {
                        let account_id = template.account_id.clone();
                        this.compose = Some(ComposeForm::from_template(template, to, window, cx));
                        this.load_signature(account_id, window, cx);
                        then(this, window, cx);
                    }
                }
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    /// The system's file picker, several at once. Reading happens on the
    /// core runtime, not in the window: a large file from a network drive
    /// should not freeze the UI.
    fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(mail_texts::attach().into()),
        });
        // The picker window belongs to this form, not to the next one.
        let meant = self
            .compose
            .as_ref()
            .map(|compose_form| compose_form.draft.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let paths = match selection.await {
                Ok(Ok(Some(paths))) => paths,
                // Cancelled.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "file picker");
                    this.update(cx, |this, cx| {
                        this.hint = Some(mail_texts::file_picker_failed(error));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                let is_open = this
                    .compose
                    .as_ref()
                    .map(|compose_form| &compose_form.draft.id);
                if is_open == meant.as_ref() {
                    this.attach_files(paths, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn send_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        if compose_form.running {
            return;
        }
        if compose_form.draft.hangs_on {
            self.hint = Some(mail_texts::attachments_still_reading().to_owned());
            cx.notify();
            return;
        }
        if drafts::without_own_text(
            compose_form.kind,
            &compose_form.text.read(cx).document().as_text(),
        ) && compose_form.kind != ComposeKind::Forward
        {
            self.hint = Some(mail_texts::message_empty().to_owned());
            cx.notify();
            return;
        }
        let account_id = compose_form.account_id.clone();
        self.hint = None;
        // The draft is what gets sent. If the app crashes meanwhile, it is
        // still there.
        let Some(draft_id) = self.draft_for_sending(cx) else {
            return;
        };
        if let Some(compose_form) = self.compose.as_mut() {
            compose_form.running = true;
        }
        cx.notify();

        // Then sync and read again: the list AND the open conversation.
        // Otherwise the own reply is in the timeline, but the list still
        // counts one message too few.
        let folder = self.selected_folder.clone();
        let thread = self.selected_thread.clone();
        let request = folder.clone().map(|id| self.list_request(id));
        let asked = request.clone();
        self.in_core(
            window,
            cx,
            async move {
                core.send_draft(draft_id)
                    .await
                    .map_err(|error| error.to_string())?;
                let (Some(folder_id), Some(request)) = (folder, request) else {
                    return Ok((None, None));
                };
                core.sync(folder_id.clone()).await.ok();
                let list = request.read(&core).await.ok();
                let history = match thread {
                    Some(thread_id) => core.thread(folder_id, thread_id).await.ok(),
                    None => None,
                };
                Ok((list, history))
            },
            move |this, result: Reloaded, window, cx| match result {
                Ok((list, history)) => {
                    tracing::info!("mail sent");
                    // Close the form only AFTER success. Whoever closes it
                    // before loses the text if the server rejects it.
                    this.compose = None;
                    this.hint = Some(mail_texts::sent_done().to_owned());
                    if let (Some(list), Some(request)) = (list, asked)
                        && this.request_is_current(&request)
                        && !this.request_too_short(&request)
                    {
                        this.adopt_list(list);
                    }
                    if let Some(messages) = history {
                        this.thread_ready(Ok(messages), window, cx);
                    }
                    // The draft's copy on the server is outdated.
                    this.drafts_to_server(account_id, window, cx);
                }
                Err(reason) => {
                    tracing::warn!(%reason, "sending failed");
                    if let Some(compose_form) = this.compose.as_mut() {
                        compose_form.running = false;
                    }
                    // What was typed meanwhile is not saved yet.
                    this.after_failed_send(window, cx);
                    this.hint = Some(reason);
                }
            },
        );
    }

    /// Mark single messages of the open conversation as seen. The
    /// conversation itself stays unread as long as one of them still is.
    fn messages_seen(
        &mut self,
        message_ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if message_ids.is_empty() {
            return;
        }
        let Some((core, folder_id, thread_id)) = self.thread_reference() else {
            return;
        };
        for message in &mut self.messages {
            if message_ids.contains(&message.id) {
                message.unread = false;
            }
        }
        let still_unread = self.messages.iter().any(|n| n.unread);
        for row in self.rows_of(&folder_id, &thread_id) {
            row.unread = still_unread;
        }
        self.thread_state += 1;
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.set_messages_seen(folder_id, thread_id, message_ids, true)
                    .await
                    .map_err(|error| error.to_string())
            },
            Self::seen_set,
        );
    }

    /// Like `flag_set` — and read the open conversation once more: a reload
    /// that overlapped with the flag was discarded.
    fn seen_set(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flag_set(result, window, cx);
        self.reload_thread(window, cx);
    }

    /// Seen or unread — for the open conversation (toolbar) or the one a
    /// right-click points at.
    fn set_seen(
        &mut self,
        seen: bool,
        target: context_menu::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let open_with_it = self.open_in_target(&target);
        if open_with_it {
            for message in &mut self.messages {
                message.unread = !seen;
            }
            self.thread_state += 1;
        }
        // Update the list right away so the dot switches at once — the core
        // has already written locally.
        let context_menu::Target {
            folder_id,
            thread_ids,
        } = target;
        for thread_id in &thread_ids {
            for row in self.rows_of(&folder_id, thread_id) {
                row.unread = !seen;
            }
        }
        cx.notify();
        self.in_core(
            window,
            cx,
            // One failure does not stop the others (#11780).
            async move {
                let mut results = Vec::new();
                for thread_id in thread_ids {
                    results.push(
                        core.set_seen(folder_id.clone(), thread_id, seen)
                            .await
                            .map_err(|error| error.to_string()),
                    );
                }
                let outcome = multi_select::BatchOutcome::from_results(results);
                match outcome.notice(if seen {
                    mail_texts::batch_marked_read()
                } else {
                    mail_texts::batch_marked_unread()
                }) {
                    Some(notice) => Err(notice),
                    None => Ok(()),
                }
            },
            move |this, result, window, cx| {
                if open_with_it {
                    this.seen_set(result, window, cx)
                } else {
                    this.flag_set(result, window, cx)
                }
            },
        );
    }

    fn text_selection(
        &mut self,
        flagged: bool,
        target: context_menu::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let context_menu::Target {
            folder_id,
            thread_ids,
        } = target;
        for thread_id in &thread_ids {
            for row in self.rows_of(&folder_id, thread_id) {
                row.flagged = flagged;
            }
        }
        cx.notify();
        self.in_core(
            window,
            cx,
            // One failure does not stop the others (#11780).
            async move {
                let mut results = Vec::new();
                for thread_id in thread_ids {
                    results.push(
                        core.set_flagged(folder_id.clone(), thread_id, flagged)
                            .await
                            .map_err(|error| error.to_string()),
                    );
                }
                let outcome = multi_select::BatchOutcome::from_results(results);
                match outcome.notice(if flagged {
                    mail_texts::batch_flagged()
                } else {
                    mail_texts::batch_unflagged()
                }) {
                    Some(notice) => Err(notice),
                    None => Ok(()),
                }
            },
            Self::flag_set,
        );
    }

    fn flag_set(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            // Seen or not changes the count at the folders.
            Ok(()) => self.refresh_folders(window, cx),
            Err(reason) => {
                tracing::warn!(%reason, "flag not set");
                self.hint = Some(reason);
                // Some may have gone through (#11780): show the real state,
                // not the one the list assumed.
                self.refresh_folders(window, cx);
                self.reload_list(window, cx);
            }
        }
    }

    /// Catch up the counts at the folders — from the local database, not
    /// from the server. The folder list itself stays as it is.
    fn refresh_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(account) = self.selected_account.clone() {
            self.refresh_counts(account, window, cx);
        }
    }

    fn refresh_counts(&mut self, account: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let asked = account.clone();
        self.in_core(
            window,
            cx,
            async move { core.count_unread(account).await },
            move |this, result, _window, cx| {
                if let Ok(per_folder) = result {
                    this.set_counts(&asked, &per_folder);
                    cx.notify();
                }
            },
        );
    }

    /// No opening in the browser yet: that is a step outside, and it must be
    /// explicitly wanted. Until then at least it becomes visible WHERE a link
    /// leads — with mail from strangers that is the more important half.
    /// A link is not opened right away. First the real target is shown —
    /// the visible text of a link says nothing about where it leads, and
    /// every phishing mail lives on exactly that.
    ///
    /// `text` is what the link visibly shows — if it names a different
    /// domain than the one it leads to, the prompt warns.
    fn link_clicked(
        &mut self,
        target: String,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let small = target.trim().to_ascii_lowercase();
        if let Some(address) = small.strip_prefix("mailto:").map(|_| &target.trim()[7..]) {
            let address = address.split('?').next().unwrap_or_default().to_owned();
            self.open_compose(ComposeKind::New, None, Some(address), window, cx);
        } else if small.starts_with("https://") || small.starts_with("http://") {
            self.link_question = Some(link::Prompt::new(target, text.as_deref()));
            // So that Esc closes the prompt.
            window.focus(&self.focus_handle, cx);
        } else {
            self.hint = Some(mail_texts::link_not_opened(&target));
        }
        cx.notify();
    }

    /// Expand or collapse a card. Expanded means seen — only this message,
    /// not the other new ones next to it.
    fn expand(&mut self, message_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.expanded.remove(&message_id) {
            self.expanded.insert(message_id.clone());
            let unread = self
                .messages
                .iter()
                .any(|message| message.id == message_id && message.unread);
            if unread {
                self.messages_seen(vec![message_id], window, cx);
            }
        }
        cx.notify();
    }

    /// Shows or hides the quoted history of a message.
    fn toggle_history(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.history_open.remove(&message_id) {
            self.history_open.insert(message_id.clone());
        }
        self.redraw(&message_id);
        cx.notify();
    }

    /// Shows the repeated signature in full or again as one line.
    fn toggle_signature(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.signature_open.remove(&message_id) {
            self.signature_open.insert(message_id.clone());
        }
        self.redraw(&message_id);
        cx.notify();
    }

    /// Opens or closes the panel below the header of a message.
    fn toggle_view_panel(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.view_panel_open.remove(&message_id) {
            self.view_panel_open.insert(message_id);
        }
        cx.notify();
    }

    /// Request the original view again on the next draw — with the version
    /// that applies then.
    fn redraw(&mut self, message_id: &str) {
        if let Some(original) = self.originals.get_mut(message_id) {
            original.requested = (0.0, 0.0, 0, false);
        }
    }

    /// What of a message is visible: without the found history, without the
    /// repeated signature — depending on what is expanded. `None`: all.
    fn version<'a>(&self, message: &'a MessageInfo) -> Option<&'a str> {
        let quote_fold = message.quote_fold.as_ref()?;
        if self.history_open.contains(&message.id) {
            return None;
        }
        quote_fold
            .without_signature
            .as_deref()
            .filter(|_| !self.signature_open.contains(&message.id))
            .or(quote_fold.without_quote.as_deref())
    }

    /// The same as a document for the plain view.
    fn version_document(&self, message: &MessageInfo) -> Option<&MailDocument> {
        let quote_fold = message.quote_fold.as_ref()?;
        if self.history_open.contains(&message.id) {
            return None;
        }
        let (without_history, without_signature) = self.folded.get(&message.id)?;
        without_signature
            .as_ref()
            .filter(|_| {
                quote_fold.without_signature.is_some() && !self.signature_open.contains(&message.id)
            })
            .or(without_history.as_ref())
    }

    fn toggle_quotes(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.quotes_open.remove(&message_id) {
            self.quotes_open.insert(message_id);
        }
        cx.notify();
    }

    /// Fetch an image: `cid:` from the mail, everything else from the
    /// foreign server.
    fn load_image(
        &mut self,
        message_id: String,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let key = (message_id.clone(), source.clone());
        if self.images.contains_key(&key) {
            return;
        }
        self.in_core(
            window,
            cx,
            async move {
                if source.starts_with("cid:") {
                    core.inline_image(message_id, source).await
                } else {
                    core.remote_image(source).await
                }
                .map_err(|error| error.to_string())
            },
            move |this, result, _window, _cx| match result {
                Ok(content) => match image_format(&content.media_type) {
                    Some(format) => {
                        this.images
                            .insert(key, Arc::new(Image::from_bytes(format, content.content)));
                    }
                    None => tracing::debug!(ty = %content.media_type, "unknown image format"),
                },
                Err(reason) => tracing::warn!(%reason, "image not loadable"),
            },
        );
    }

    /// Remote image addresses of a message: those from the flat document and
    /// those the original view asked for (there, background images from CSS
    /// are added, which the document does not know).
    fn foreign_image_sources(&self, message: &MessageInfo) -> Vec<String> {
        let mut sources: Vec<String> = image_sources(message)
            .into_iter()
            .filter(|source| from_the_network(source))
            .collect();
        if let Some(drawn) = self
            .originals
            .get(&message.id)
            .and_then(|original| original.drawn.as_ref())
        {
            for source in &drawn.missing_sources {
                if from_the_network(source) && !sources.contains(source) {
                    sources.push(source.clone());
                }
            }
        }
        sources
    }

    /// Request the original view for a width — from measuring the surface,
    /// so on every width change of the window.
    fn request_original(
        &mut self,
        message_id: String,
        width: f32,
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(html) = self.messages.iter().find_map(|message| {
            match (&message.body, message.id == message_id) {
                (mail_core::Body::Html { html, .. }, true) => {
                    Some(self.version(message).unwrap_or(html).to_owned())
                }
                _ => None,
            }
        }) else {
            return;
        };

        // Release originals of messages that are no longer open — a
        // newsletter quickly takes up tens of megabytes of pixels.
        let is_open: HashSet<&str> = self.messages.iter().map(|n| n.id.as_str()).collect();
        let gone: Vec<String> = self
            .originals
            .keys()
            .filter(|id| !is_open.contains(id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            if let Some(original) = self.originals.remove(&id) {
                allow_images(original.drawn, window, cx);
            }
            self.painter.forget(id);
        }

        // Only images that are already loaded: `cid:` always, remote ones
        // only after consent — they only get into `images` then anyway.
        let images: HashMap<String, Arc<Vec<u8>>> = self
            .images
            .iter()
            .filter(|((id, _), _)| *id == message_id)
            .map(|((_, source), image)| (source.clone(), Arc::new(image.bytes.clone())))
            .collect();
        let dark = cx.theme().is_dark();
        let key = (width, scale, images.len(), dark);
        let original = self
            .originals
            .entry(message_id.clone())
            .or_insert_with(|| Original {
                requested: (0.0, 0.0, 0, false),
                since: Instant::now(),
                drawn: None,
                surface: Default::default(),
                tried: HashSet::new(),
                pointer: Default::default(),
                role: ScrollHandle::new(),
            });
        if original.requested == key {
            return;
        }
        original.requested = key;
        let since = original.since;

        let receiving = self.painter.paint(
            message_id.clone(),
            original_job(html, width, scale, images, dark, &self.mail_font),
        );
        cx.spawn_in(window, async move |this, cx| {
            // Cancelled means: a newer job has overtaken this one.
            let Ok(appearance) = receiving.await else {
                return;
            };
            let duration = appearance.duration;
            let scale = appearance.scale;
            let reason = appearance.tiles.last().and_then(|tile| {
                let position = (tile.height.checked_sub(1)? * tile.width * 4) as usize;
                let color = tile.rgba.get(position..position + 3)?;
                Some(u32::from_be_bytes([0, color[0], color[1], color[2]]))
            });
            let tiles = cx
                .background_spawn(async move {
                    appearance
                        .tiles
                        .into_iter()
                        .map(|tile| {
                            let image = tile_image(&tile);
                            (
                                tile.top as f32 / scale,
                                tile.width as f32 / scale,
                                tile.height as f32 / scale,
                                image,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let drawn = Drawn {
                height: appearance.height,
                width: appearance.width,
                tiles,
                missing_sources: appearance.missing,
                reason,
            };
            this.update_in(cx, |this, window, cx| {
                this.original_done(message_id, drawn, duration, since, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn original_done(
        &mut self,
        message_id: String,
        drawn: Drawn,
        duration: std::time::Duration,
        since: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(original) = self.originals.get_mut(&message_id) else {
            allow_images(Some(drawn), window, cx);
            return;
        };
        let first_time = original.drawn.is_none();
        let missing_sources = drawn.missing_sources.clone();
        let old_result = original.drawn.replace(drawn);
        allow_images(old_result, window, cx);
        tracing::info!(
            target: "rustymail::original",
            message = %message_id,
            draw_ms = duration.as_millis() as u64,
            since_request_ms = since.elapsed().as_millis() as u64,
            first_time,
            "original view drawn"
        );

        // What the HTML wanted and we may have: `cid:` from the mail, remote
        // ones only if they were allowed for this message.
        let allowed = self.remote_images.contains(&message_id);
        let mut fetch = Vec::new();
        for source in missing_sources {
            let foreign = !source.starts_with("cid:");
            // `blob:`, `file:`, relative paths: nobody loads those, not even
            // after consent — the frame stays (#11546).
            if foreign && !from_the_network(&source) {
                continue;
            }
            if (!foreign || allowed) && original.tried.insert(source.clone()) {
                fetch.push(source);
            }
        }
        for source in fetch {
            self.load_image(message_id.clone(), source, window, cx);
        }
        cx.notify();
    }

    fn allow_remote_images(
        &mut self,
        message_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remote_images.insert(message_id.clone());
        let sources: Vec<String> = self
            .messages
            .iter()
            .find(|message| message.id == message_id)
            .map(|message| self.foreign_image_sources(message))
            .unwrap_or_default();
        if let Some(original) = self.originals.get_mut(&message_id) {
            original.tried.extend(sources.iter().cloned());
        }
        for source in sources {
            self.load_image(message_id.clone(), source, window, cx);
        }
        cx.notify();
    }

    /// Opening puts the attachment into the cache and hands it to the
    /// system; saving puts it into the download folder.
    fn fetch_attachment(
        &mut self,
        attachment: AttachmentInfo,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let folder = if save {
            download_dir()
        } else {
            cache().join(folder_name(&attachment.id))
        };
        self.in_core(
            window,
            cx,
            async move {
                let content = core
                    .attachment(attachment.id)
                    .await
                    .map_err(|error| error.to_string())?;
                std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                let target = if save {
                    free_name(&folder, &content.file_name)
                } else {
                    folder.join(&content.file_name)
                };
                std::fs::write(&target, &content.content).map_err(|error| error.to_string())?;
                Ok::<PathBuf, String>(target)
            },
            move |this, result, _window, cx| match result {
                Ok(target) => {
                    if save {
                        this.hint = Some(mail_texts::saved_at_path(target.display()));
                    } else {
                        cx.open_with_system(&target);
                    }
                }
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    /// Opens the settings — for an account or, with `None`, for a new one.
    fn open_settings(
        &mut self,
        account_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // If a mail is being sent, the form stays behind.
        self.close_compose(window, cx);
        self.settings = Some(Settings::new(account_id.clone()));
        self.create_font_choice(window, cx);
        self.read_remote_content_permissions(window, cx);
        self.signature_form.clear(window, cx);
        let Some(account_id) = account_id else {
            self.fields.clear(window, cx);
            cx.notify();
            return;
        };
        self.load_signature(account_id.clone(), window, cx);
        let Some(core) = self.core.clone() else {
            return;
        };
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.account_settings(account_id)
                    .await
                    .map_err(|error| error.to_string())
            },
            |this, result, window, cx| {
                let Some(settings) = this.settings.as_mut() else {
                    return;
                };
                settings.loading = false;
                match result {
                    Ok(account) => {
                        // Another account chosen meanwhile? Then the answer
                        // no longer belongs in this form.
                        if settings.account_id.as_deref() != Some(account.id.as_str()) {
                            return;
                        }
                        settings.protocol = account.protocol;
                        settings.tls_mode = account.connection.tls_mode;
                        settings.auth_method = account.connection.auth_method;
                        settings.provider = account.connection.provider;
                        settings.area = account.area;
                        settings.saved_area = account.area;
                        this.fields.fill(&account, window, cx);
                    }
                    Err(reason) => settings.hint = Some(reason),
                }
            },
        );
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = None;
        cx.notify();
    }

    /// IMAP or JMAP. If the port field still holds the standard port of the
    /// other protocol, it is swapped too — switching leaves a custom port as
    /// it is.
    fn choose_protocol(
        &mut self,
        protocol: MailProtocol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let before = Form::default_port(settings.protocol).to_string();
        settings.protocol = protocol;
        settings.check = None;
        let port = self.fields.port.read(cx).value().trim().to_owned();
        if port.is_empty() || port == before {
            let new = Form::default_port(protocol).to_string();
            self.fields
                .port
                .update(cx, |field, cx| field.set_value(new, window, cx));
        }
        cx.notify();
    }

    /// TLS or STARTTLS when reading. If the port field still holds the usual
    /// port of the other kind (993 / 143), it is swapped too — the choice
    /// leaves a custom port as it is.
    fn choose_tls_mode(&mut self, tls_mode: TlsMode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        settings.tls_mode = tls_mode;
        settings.check = None;
        let port = self.fields.port.read(cx).value().trim().to_owned();
        if port.is_empty() || port == "993" || port == "143" {
            let new = match tls_mode {
                TlsMode::Tls => "993",
                TlsMode::Starttls => "143",
            };
            self.fields
                .port
                .update(cx, |field, cx| field.set_value(new, window, cx));
        }
        cx.notify();
    }

    fn settings_draft(&mut self, cx: &mut Context<Self>) -> Option<(NewAccount, Option<String>)> {
        let settings = self.settings.as_mut()?;
        if settings.loading {
            return None;
        }
        match self
            .fields
            .read(settings.protocol, settings.tls_mode, cx)
            .to_draft(settings.auth_method)
        {
            Ok(mut draft) => {
                draft.connection.provider = settings.provider;
                Some((draft, settings.account_id.clone()))
            }
            Err(reason) => {
                settings.hint = Some(reason);
                cx.notify();
                None
            }
        }
    }

    /// Checks what the form holds — before saving. For an existing account
    /// an empty password field counts as "the saved one".
    fn check_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some((draft, account_id)) = self.settings_draft(cx) else {
            return;
        };
        if let Some(settings) = self.settings.as_mut() {
            settings.check_running = true;
            settings.check = None;
            settings.hint = None;
        }
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.check_draft(draft, account_id)
                    .await
                    .map_err(|error| error.to_string())
            },
            |this, result, _window, _cx| {
                let Some(settings) = this.settings.as_mut() else {
                    return;
                };
                settings.check_running = false;
                match result {
                    Ok(health) => settings.check = Some(health),
                    Err(reason) => settings.hint = Some(reason),
                }
            },
        );
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some((draft, account_id)) = self.settings_draft(cx) else {
            return;
        };
        if account_id.is_none() && draft.secret.is_empty() {
            if let Some(settings) = self.settings.as_mut() {
                settings.hint = Some(mail_texts::needs_password().to_owned());
            }
            cx.notify();
            return;
        }
        let mut new_area = None;
        if let Some(settings) = self.settings.as_mut() {
            settings.running = true;
            settings.hint = None;
            new_area = settings.changed_area();
        }
        cx.notify();
        let signature = self.fields.signature.read(cx).value().to_string();
        let signature_kind = self.signature_form.kind;
        let (signature_document, signature_images) = self.signature_form.to_save(cx);
        let formatted = self.signature_form.formatted;

        self.in_core(
            window,
            cx,
            async move {
                let id = match account_id {
                    None => core.create_account(draft).await,
                    Some(account_id) => {
                        let change = AccountChange {
                            label: draft.label,
                            address: draft.address,
                            sender_name: draft.sender_name,
                            protocol: draft.protocol,
                            connection: draft.connection,
                            secret: (!draft.secret.is_empty()).then_some(draft.secret),
                        };
                        core.edit_account(account_id.clone(), change)
                            .await
                            .map(|()| account_id)
                    }
                }
                .map_err(|error| error.to_string())?;
                if let Some(area) = new_area {
                    core.set_account_area(id.clone(), area)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                core.set_signature(id.clone(), Some(signature))
                    .await
                    .map_err(|error| error.to_string())?;
                // The plain-text signature stays saved in any case; the kind
                // decides which one applies.
                match signature_kind {
                    mail_core::SignatureKind::Html => core
                        .set_signature_document(id.clone(), signature_document, signature_images)
                        .await
                        .map(drop),
                    mail_core::SignatureKind::Text => core
                        .set_signature_kind(id.clone(), mail_core::SignatureKind::Text)
                        .await
                        .map(drop),
                }
                .map_err(|error| error.to_string())?;
                core.set_compose_format(id.clone(), formatted)
                    .await
                    .map_err(|error| error.to_string())?;
                // Check right away and save the result: otherwise an account
                // just checked successfully would show as "nicht geprüft".
                let health = core
                    .check_connection(id.clone())
                    .await
                    .map_err(|error| error.to_string())?;
                Ok::<_, String>((id, health))
            },
            move |this, result, window, cx| {
                let Some(settings) = this.settings.as_mut() else {
                    return;
                };
                settings.running = false;
                match result {
                    Ok((id, health)) => {
                        settings.saved_area = new_area.unwrap_or(settings.saved_area);
                        settings.check = Some(health);
                        let was_new = settings.account_id.is_none();
                        settings.account_id = Some(id.clone());
                        settings.hint = Some(
                            if was_new {
                                mail_texts::created()
                            } else {
                                mail_texts::saved_sentence_short()
                            }
                            .to_owned(),
                        );
                        // The password is now in the keyring and has no
                        // business in the field any more.
                        this.fields
                            .password
                            .update(cx, |field, cx| field.set_value("", window, cx));
                        // The server may be a different one.
                        this.other_accounts.remove(&id);
                        this.load_accounts(window, cx);
                        this.load_signature(id.clone(), window, cx);
                        // New account or the open one: read the folders
                        // again. The server may have changed.
                        if was_new || this.selected_account.as_deref() == Some(id.as_str()) {
                            this.selected_thread = None;
                            this.threads.clear();
                            this.choose_account(id, window, cx);
                        }
                    }
                    Err(reason) => settings.hint = Some(reason),
                }
            },
        );
    }

    fn remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move {
                core.remove_account(id)
                    .await
                    .map_err(|error| error.to_string())
            },
            |this, result, window, cx| match result {
                Ok(()) => {
                    this.selected_account = None;
                    this.selected_folder = None;
                    this.selected_thread = None;
                    this.folder.clear();
                    this.threads.clear();
                    this.messages.clear();
                    this.settings = None;
                    this.hint = Some(mail_texts::account_removed().to_owned());
                    this.load_accounts(window, cx);
                }
                Err(reason) => {
                    if let Some(settings) = this.settings.as_mut() {
                        settings.hint = Some(reason);
                    }
                }
            },
        );
    }
}

impl Render for Mailbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window_width = f32::from(window.viewport_size().width);
        #[cfg(unix)]
        {
            self.window_width -= module_rail::WIDTH;
        }
        let root = h_flex();
        #[cfg(unix)]
        let root = root
            .key_context(self.module.key_context())
            .on_action(cx.listener(|this, _: &module_rail::ShowMail, window, cx| {
                this.show_module(module_rail::AppModule::Mail, window, cx)
            }))
            .on_action(cx.listener(|this, _: &module_rail::ShowTasks, window, cx| {
                this.show_module(module_rail::AppModule::Tasks, window, cx)
            }))
            .child(self.module_rail(cx));
        #[cfg(not(unix))]
        let root = root.key_context("Mailbox");
        root.size_full()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenSearch, window, cx| this.open_search(window, cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                // First Esc closes the prompt before a link.
                if this.link_question.take().is_some() || this.empty_trash.dismiss() {
                    cx.notify();
                } else if !this.filing.selection.is_empty() {
                    this.filing.selection.clear();
                    cx.notify();
                } else if this.search_result.is_none() && this.list_options.filtered() {
                    this.filter(Default::default(), window, cx);
                } else {
                    this.end_search(window, cx)
                }
            }))
            .on_action(
                cx.listener(|this, _: &gpui_kit::base::input::Copy, window, cx| {
                    this.copy_action(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &SyncAccount, window, cx| {
                if let Some(account_id) = this.selected_account.clone() {
                    this.sync_account(account_id, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &multi_select::DeleteThreads, window, cx| {
                    this.delete_threads(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &multi_select::SelectAllThreads, _window, cx| {
                    this.select_all_threads(cx)
                }),
            )
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.columns(window, cx))
    }
}

impl Mailbox {
    /// What stands beside the rail.
    fn columns(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(unix)]
        if self.settings.is_none() && self.module == module_rail::AppModule::Tasks {
            return self.tasks.clone().into_any_element();
        }
        let row = pane_widths::follow_drag(h_flex(), self.drags, cx)
            .flex_1()
            .min_w_0()
            .h_full();
        // The settings have their own navigation (#11742).
        if self.settings.is_some() {
            return row.child(self.column_settings(cx)).into_any_element();
        }
        row.child(self.column_accounts(cx))
            .child(self.column_threads(cx))
            .child(if self.compose.is_some() {
                self.column_compose(cx).into_any_element()
            } else if let Some(review) = self.column_folder_review(cx) {
                review
            } else if self.selected_thread.is_some() {
                self.column_thread(window, cx).into_any_element()
            } else {
                self.column_empty(cx).into_any_element()
            })
            .into_any_element()
    }

    /// The sidebar: "Neue E-Mail" at the top, below it each account's
    /// folders, the settings at the bottom. System folders first and in a
    /// fixed order — an inbox that sits at the top with one provider and
    /// between "Junk" and "Archiv" with another has to be searched for every
    /// time.
    fn column_accounts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.settings.is_some();
        // Then no folder is on the right, and none is highlighted.
        let without_folders = is_open;
        let mut list = v_flex().gap_4().px_2().pb_3();

        if self.accounts.is_empty() {
            list = list.child(div().px_2().child(quiet(mail_texts::no_account_yet(), cx)));
        } else if !self
            .accounts
            .iter()
            .any(|account| area_switch::shows(self.area, account))
        {
            list = list.child(
                div()
                    .px_2()
                    .child(quiet(mail_texts::no_account_in_area(), cx)),
            );
        }

        for (index, account) in self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, account)| area_switch::shows(self.area, account))
        {
            let chosen = self.selected_account.as_deref() == Some(account.id.as_str());
            let id = account.id.clone();
            let log_in = matches!(account.health, Health::LoginRequired { .. });
            let broken = log_in || matches!(account.health, Health::Broken { .. });

            let expanded = self.sidebar_collapse.is_open(&account.id);
            // Its open folder is not visible: then the header shows which
            // account one is in.
            let here = chosen && !expanded && !without_folders;
            let unread = if expanded {
                0
            } else {
                self.account_unread(&account.id)
            };
            let collapse_button = self.collapse_button(index, account, cx);
            let sync_button = self.sync_button(index, account, cx);
            let theme = cx.theme();

            let header = h_flex()
                .id(("konto", index))
                // For a screen reader the same as the arrow.
                .role(Role::Button)
                .aria_label(mail_texts::folders_of(&account.label))
                .aria_expanded(expanded)
                .h(px(26.0))
                .pl_1()
                .pr_2()
                .gap_1p5()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .when(here, |header| header.bg(theme.list_active))
                .when(!here, |header| {
                    header.hover(|style| style.bg(theme.list_hover))
                })
                .child(collapse_button)
                .child(
                    div()
                        .id(("account-title", index))
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if here {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .child(account.label.clone())
                        // Here and not at the header: the buttons in it have
                        // their own.
                        .tooltip(move |window, cx| {
                            let text = sidebar_collapse::toggle_hint(expanded);
                            gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
                        }),
                )
                .when(unread > 0, |header| {
                    header.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if here {
                                theme.foreground
                            } else {
                                color_scheme::unread_count(theme)
                            })
                            .child(unread.to_string()),
                    )
                })
                .when(broken, |header| {
                    header.child(
                        Icon::new(Symbol::TriangleAlert)
                            .xsmall()
                            .text_color(theme.warning),
                    )
                })
                .child(sync_button)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.title_clicked(id.clone(), window, cx)
                }));

            let mut group = v_flex()
                .gap_px()
                .child(header)
                .children(self.sync_failure(index, account, cx));
            if log_in {
                // The account stands still until someone does something —
                // that belongs where one looks, not only in the settings.
                let id = account.id.clone();
                group = group.child(
                    h_flex().px_2().pb_1().child(
                        Button::new(("neu-anmelden", index)) // i18n: keep — element id
                            .outline()
                            .xsmall()
                            .label(mail_texts::log_in_again())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_settings(Some(id.clone()), window, cx)
                            })),
                    ),
                );
            }

            if expanded {
                if let Some(text) = self.folder_placeholder(&account.id) {
                    group = group.child(div().px_2().py_1().child(quiet(text, cx)));
                }
                let strip = folder_tree::sorted(self.folders_of(&account.id));
                // Under the account one small step to the right, and one
                // more per level of subfolders (#11775, `folder_tree.rs`).
                for (folder, level) in folder_tree::tree(&strip) {
                    let folder_open = !without_folders
                        && self.selected_folder.as_deref() == Some(folder.id.as_str());
                    // Drafts are counted, seen or not; everywhere else what
                    // counts is what nobody has looked at yet.
                    let num = match folder.role {
                        FolderRole::Drafts => folder.total,
                        FolderRole::Sent | FolderRole::Trash => 0,
                        _ => folder.unread,
                    };
                    let (account_id, id) = (account.id.clone(), folder.id.clone());
                    let row = self
                        .page_row(
                            ElementId::from(SharedString::from(format!("ordner-{id}"))),
                            folder_icon(&folder.role),
                            folder_display_name(folder),
                            num,
                            folder_open,
                            cx,
                        )
                        // `page_row` pads 8 px on the left; the indent goes
                        // inside the row, so hover and selection keep the full
                        // width.
                        .pl(px(8.0 + folder_tree::INDENT_STEP * (level + 1) as f32));
                    group = group.child(self.filing_place(row, folder, cx).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.folder_clicked(account_id.clone(), id.clone(), window, cx)
                        },
                    )));
                }
            }
            list = list.child(group);
        }

        let settings = self
            .page_row(
                ElementId::from("einstellungen"),
                Symbol::Settings,
                mail_texts::settings().to_owned(),
                0,
                is_open,
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if is_open {
                    this.close_settings(cx);
                } else {
                    let account = this.selected_account.clone();
                    this.open_settings(account, window, cx);
                }
            }));

        let mailbox = cx.entity().downgrade();
        let switch = area_switch::area_switch(
            self.area,
            move |filter, window, cx| {
                let _ = mailbox.update(cx, |this, cx| this.choose_area(filter, window, cx));
            },
            cx,
        );
        let new = Button::new("neue-mail") // i18n: keep — element id
            .primary()
            .w_full()
            .icon(Symbol::SquarePen)
            .label(mail_texts::new_email())
            .disabled(self.selected_account.is_none())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.settings.is_some() {
                    this.close_settings(cx);
                }
                this.open_compose(ComposeKind::New, None, None, window, cx)
            }));

        v_flex()
            .w(px(self.widths().sidebar))
            .h_full()
            .flex_shrink_0()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(v_flex().p_3().gap_2().child(switch).child(new))
            .child(
                div()
                    .id("spalte-konten")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(settings),
            )
            .child(pane_widths::divider(pane_widths::Edge::Sidebar, cx))
    }

    /// A row of the sidebar: icon, name, the count on the right.
    fn page_row(
        &self,
        id: ElementId,
        symbol: Symbol,
        name: String,
        num: u32,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        h_flex()
            .id(id)
            .h(px(30.0))
            .px_2()
            .gap_2p5()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .when(chosen, |row| {
                row.bg(theme.list_active).text_color(theme.foreground)
            })
            .when(!chosen, |row| row.hover(|style| style.bg(theme.list_hover)))
            .child(Icon::new(symbol).small().text_color(if chosen {
                color_scheme::accent_text(theme)
            } else {
                theme.muted_foreground
            }))
            .child(div().flex_1().truncate().child(name))
            .when(num > 0, |row| {
                row.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if chosen {
                            theme.foreground
                        } else {
                            color_scheme::unread_count(theme)
                        })
                        .child(num.to_string()),
                )
            })
    }

    /// The conversation list. This is where it is decided whether the app is
    /// fast: a folder with 40,000 messages must not build 40,000 rows, only
    /// the visible ones. `uniform_list` does exactly that — all rows are the
    /// same height, so the list works out from the scroll position which
    /// ones to build.
    fn column_threads(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let folder = self
            .selected_folder
            .as_deref()
            .and_then(|id| self.folder.iter().find(|folder| folder.id == id));
        let title = folder.map(folder_display_name).unwrap_or_default();
        let unread = folder.map(|folder| folder.unread).unwrap_or(0);

        let header = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(unread > 0, |header| {
                header.child(
                    quiet(mail_texts::unread_count(unread as u64), cx)
                        .text_color(color_scheme::unread_count(cx.theme())),
                )
            })
            .children(self.list_menu(cx));

        let search_row = div()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                text_field::text_field(
                    &self.search_field,
                    Input::new(&self.search_field)
                        .small()
                        .prefix(Icon::new(Symbol::Search).xsmall())
                        .cleanable(true),
                ),
            );

        if let Some(result) = &self.search_result {
            let count = result.hits.len();
            let list = if count == 0 {
                div()
                    .p_4()
                    .child(quiet(
                        if result.local_only {
                            mail_texts::no_hits_here()
                        } else {
                            mail_texts::no_hits_on_server_either()
                        },
                        cx,
                    ))
                    .into_any_element()
            } else {
                uniform_list(
                    "suchtreffer",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        range
                            .map(|position| this.hit_row(position, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.hits_scroll)
                .size_full()
                .into_any_element()
            };
            let header = h_flex()
                .h(px(HEADER_HEIGHT))
                .flex_shrink_0()
                .px_4()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(mail_texts::search()),
                )
                .child(quiet(
                    match count as u32 {
                        0 => mail_texts::no_hits().to_owned(),
                        SEARCH_HITS => mail_texts::newest_hits(SEARCH_HITS.into()),
                        n => mail_texts::hits(n.into()),
                    },
                    cx,
                ));
            return v_flex()
                .w(px(self.widths().list))
                .h_full()
                .flex_shrink_0()
                .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
                .child(header)
                .child(search_row)
                .child(with_scrollbar(
                    "rollbalken-treffer",
                    list,
                    &self.hits_scroll,
                ))
                .child(self.server_search_bar(cx))
                .child(pane_widths::divider(pane_widths::Edge::List, cx));
        }

        let empty = if self.selected_folder.is_none() {
            Some(mail_texts::no_folder_chosen().to_owned())
        } else if self.loading {
            Some(mail_texts::loading_short().to_owned())
        } else if self.list_length() == 0 {
            Some(list_options::empty_hint(
                self.list_options.filter,
                &folder.map(folder_display_name).unwrap_or_default(),
            ))
        } else {
            None
        };

        let list = match empty {
            Some(text) => div().p_4().child(quiet(text, cx)).into_any_element(),
            None => uniform_list(
                "gespraeche",
                self.list_length(),
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.end_in_sight(range.end, window, cx);
                    range
                        .map(|position| match this.threads.get(position) {
                            Some(_) => this.thread_row(position, cx),
                            None => this.end_row(px(LINE_HEIGHT), cx).into_any_element(),
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.list_scroll)
            .size_full()
            .into_any_element(),
        };

        // Never dragged, the list grows with the window, within limits
        // (`pane_widths.rs`); once dragged it has the width it was given.
        v_flex()
            .w(px(self.widths().list))
            .h_full()
            .flex_shrink_0()
            .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
            // With a selection, its bar takes the place of the header — the
            // same height, so that no row slides away under the pointer.
            .child(match self.selection_bar(cx) {
                Some(selection) => selection,
                None => header.into_any_element(),
            })
            .child(search_row)
            .children(self.filter_bar(cx))
            .children(self.trash_bar(cx))
            .children(self.calendar_row(cx))
            .child(with_scrollbar(
                "rollbalken-liste", // i18n: keep — element id
                list,
                &self.list_scroll,
            ))
            .children(self.refused_bars(cx))
            .children(self.undo_bar(cx))
            .children(self.folder_review_bar(cx))
            .child(pane_widths::divider(pane_widths::Edge::List, cx))
    }

    /// Below the hits: the button for the search on the server, as long as
    /// only the local store was searched; afterwards, what it found.
    fn server_search_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let sidebar = h_flex()
            .flex_shrink_0()
            .px_4()
            .py_2()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border);
        let Some(result) = &self.search_result else {
            return sidebar.into_any_element();
        };
        if self.server_search.as_deref() == Some(result.query.as_str()) {
            return sidebar
                .child(quiet(mail_texts::searching_on_server(), cx))
                .into_any_element();
        }
        if result.local_only {
            return sidebar
                .child(
                    Button::new("auf-dem-server-suchen") // i18n: keep — element id
                        .outline()
                        .xsmall()
                        .icon(Icon::new(Symbol::Search))
                        .label(mail_texts::search_on_server())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.search_on_server(window, cx)),
                        ),
                )
                .child(quiet(mail_texts::or_enter(), cx))
                .into_any_element();
        }
        let text = if result.not_searched_folders.is_empty() {
            mail_texts::searched_on_server().to_owned()
        } else {
            let names: Vec<String> = result
                .not_searched_folders
                .iter()
                .map(|id| {
                    self.folder
                        .iter()
                        .find(|folder| &folder.id == id)
                        .map(folder_display_name)
                        .unwrap_or_else(|| {
                            id.split_once('/')
                                .map_or(id.as_str(), |(_, path)| path)
                                .to_owned()
                        })
                })
                .collect();
            mail_texts::searched_on_server_except_desktop(names.join(", "))
        };
        sidebar.child(quiet(text, cx)).into_any_element()
    }

    /// A row of the search hits: subject with highlighted words, the folder
    /// the conversation is in, and a snippet around the first hit in the
    /// text.
    fn hit_row(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(hits) = self
            .search_result
            .as_ref()
            .and_then(|result| result.hits.get(position))
        else {
            return div().id(("suchtreffer", position)).into_any_element();
        };
        let thread = &hits.row;
        let is_open = self.selected_thread.as_deref() == Some(thread.thread_id.as_str())
            && self.thread_folder.as_deref() == Some(hits.folder_id.as_str());
        let (folder_id, thread_id) = (hits.folder_id.clone(), thread.thread_id.clone());
        let folder_name = self
            .folder
            .iter()
            .find(|folder| folder.id == hits.folder_id)
            .map(folder_display_name)
            .unwrap_or_else(|| hits.folder_path.clone());
        let theme = cx.theme();
        let highlight = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: color_scheme::hit_font(theme),
            background_color: Some(theme.warning.opacity(0.28)),
            ..Default::default()
        };

        let dot = div().w(px(8.0)).flex_shrink_0().when(thread.unread, |dot| {
            dot.h(px(8.0)).rounded_full().bg(theme.list_active_border)
        });

        let excerpt = if hits.snippet.is_empty() {
            div()
                .truncate()
                .child(thread.participants.join(", "))
                .into_any_element()
        } else {
            div()
                .truncate()
                .child(highlighted(&hits.snippet, highlight))
                .into_any_element()
        };

        h_flex()
            .id(("suchtreffer", position))
            .w_full()
            .h(px(78.0))
            .pl_2()
            .pr_4()
            .gap_2()
            .items_center()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .when(is_open, |row| row.bg(theme.list_active))
            .when(!is_open, |row| {
                row.hover(|style| style.bg(theme.list_hover))
            })
            .cursor_pointer()
            .child(dot)
            .child(sender_avatar::sender_circle(
                thread.sender_avatar.as_ref(),
                theme,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .when(thread.unread, |text| text.font_weight(FontWeight::BOLD))
                                    .child(highlighted(&hits.subject, highlight)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(timestamp(thread.last_message_at)),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .gap_1()
                                    .px_1p5()
                                    .rounded_md()
                                    .bg(theme.secondary)
                                    .child(Icon::new(Symbol::Folder).xsmall())
                                    .child(folder_name),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.participants.join(", ")),
                            )
                            .when(thread.count > 1, |row| {
                                row.child(count_badge(thread.count, theme))
                            })
                            .child(div().flex_1()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .min_w_0()
                            .child(excerpt),
                    ),
            )
            .on_click({
                let (folder_id, thread_id) = (folder_id.clone(), thread_id.clone());
                cx.listener(move |this, _, window, cx| {
                    this.open_thread(folder_id.clone(), thread_id.clone(), window, cx)
                })
            })
            // A hit is always exactly one conversation: the selection only
            // applies in the list.
            .context_menu(Self::build_context_menu(
                cx.entity().downgrade(),
                context_menu::Target::single(folder_id, thread_id),
            ))
            .into_any_element()
    }

    fn thread_row(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let thread = &self.threads[position];
        let is_open = self.selected_thread.as_deref() == Some(thread.thread_id.as_str())
            || self.row_is_form(&thread.thread_id);
        let selected = self.is_selected(&thread.thread_id);
        let dragged = self.dragged_for(position);
        // Selected: a checkmark in place of the sender circle (#11780).
        let circle = self.sender_or_check(position, thread.sender_avatar.as_ref(), selected, cx);
        let theme = cx.theme();

        // Unread is shown by a dot in a column of its own, not only by bold:
        // bold alone is no difference for some people. The column stays free
        // even without a dot, so that the subjects start below each other.
        let dot = div().w(px(8.0)).flex_shrink_0().when(thread.unread, |dot| {
            dot.h(px(8.0)).rounded_full().bg(theme.list_active_border)
        });

        let row = h_flex()
            .id(("gespraech", position))
            .w_full()
            .h(px(LINE_HEIGHT))
            .pl_2()
            .pr_4()
            .gap_2()
            .items_center()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            // Selected rows show a checkmark (#11780); the old left border
            // shifted the text and coloured the row lines.
            .when(is_open || selected, |row| row.bg(theme.list_active))
            .when(!is_open && !selected, |row| {
                row.hover(|style| style.bg(theme.list_hover))
            })
            .cursor_pointer()
            .child(dot)
            .child(circle)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .when(thread.unread, |text| text.font_weight(FontWeight::BOLD))
                                    .child(thread.subject.clone()),
                            )
                            .child(match thread.snoozed_until {
                                // What is snoozed shows when it comes back.
                                Some(until) => h_flex()
                                    .flex_shrink_0()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(theme.warning)
                                    .child(Icon::new(Symbol::AlarmClock).xsmall())
                                    .child(mail_texts::until(timestamp(until))),
                                None => h_flex()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(if thread.unread {
                                        color_scheme::accent_text(theme)
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(timestamp(thread.last_message_at)),
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            // In front of the names, as on the phones: always
                            // at the same spot, however long the names are.
                            .when(thread.answered, |row| row.child(answered_icon(position)))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.participants.join(", ")),
                            )
                            .when(thread.count > 1, |row| {
                                row.child(count_badge(thread.count, theme))
                            })
                            .child(div().flex_1())
                            .when(thread.has_attachment, |row| {
                                row.child(Icon::new(Symbol::Paperclip).xsmall())
                            })
                            .when(thread.flagged, |row| {
                                row.child(
                                    Icon::new(Symbol::StarFill)
                                        .xsmall()
                                        .text_color(theme.warning),
                                )
                            }),
                    ),
            )
            .when_some(dragged, |row, dragged| {
                row.on_drag(dragged, |dragged, handle, _, cx| {
                    cx.new(|_| drag::DragImage::for_drag(dragged, handle))
                })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.row_clicked(position, event, window, cx)
            }));
        // Right-click: actions for this row (or the selection it belongs
        // to), not for the open conversation.
        match self.target_row(position) {
            Some(target) => row
                .context_menu(Self::build_context_menu(cx.entity().downgrade(), target))
                .into_any_element(),
            None => row.into_any_element(),
        }
    }

    /// The opened mail: the toolbar at the top, below it the subject and
    /// the messages, oldest first — a timeline reads from top to bottom.
    ///
    /// The column fills what is free next to the list and grows with the
    /// window — as in Outlook or Thunderbird. A fixed maximum width left it
    /// narrow on a wide screen while there was room next to it (Bastian,
    /// 14.12.2026).
    fn column_thread(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // With the open one in a selection, the toolbar acts on all of them
        // (#11780) and shows their state.
        let (is_flagged, is_unread) = match self.toolbar_target() {
            Some(target) if target.thread_ids.len() > 1 => {
                let state = self.menu_state(&target);
                (state.flagged, state.unread)
            }
            _ => (
                self.current_line().is_some_and(|row| row.flagged),
                self.current_line().is_some_and(|row| row.unread),
            ),
        };
        let subject = self.thread_subject().unwrap_or_default().to_owned();

        // Reply in the bar means the last expanded message — whoever wants
        // to reply to another one uses the buttons on it. Not simply the
        // last one: it may have only just arrived, and then the reply would
        // go to someone whose mail nobody has read.
        let last = reply_target(&self.messages, &self.expanded);
        let last_id = last.map(|message| message.id.clone());
        let several = last.is_some_and(|message| message.to.len() + message.cc.len() > 1);
        let reply = |name: &'static str,
                     symbol: Symbol,
                     hint: &'static str,
                     kind: ComposeKind,
                     cx: &mut Context<Self>| {
            let id = last.map(|message| message.id.clone());
            tool(name, symbol, hint)
                .disabled(id.is_none())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_compose(kind, id.clone(), None, window, cx)
                }))
        };

        let sidebar = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(reply(
                "antworten",
                Symbol::Reply,
                mail_texts::reply(),
                ComposeKind::Reply,
                cx,
            ))
            .when(several, |sidebar| {
                sidebar.child(reply(
                    "allen",
                    Symbol::ReplyAll,
                    mail_texts::reply_all(),
                    ComposeKind::ReplyAll,
                    cx,
                ))
            })
            .child(reply(
                "weiterleiten",
                Symbol::Forward,
                mail_texts::forward(),
                ComposeKind::Forward,
                cx,
            ))
            .child(separator_line(cx))
            .child(
                tool("archivieren", Symbol::Archive, mail_texts::archive()).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.clear_away(FolderRole::Archive, target, window, cx)
                        }
                    },
                )),
            )
            .child(
                tool("papierkorb", Symbol::Trash, mail_texts::move_to_trash()).on_click(
                    cx.listener(|this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.clear_away(FolderRole::Trash, target, window, cx)
                        }
                    }),
                ),
            )
            .child(self.snooze_button("schlummern", false, cx))
            .child(separator_line(cx))
            .child(
                tool(
                    "gelesen",
                    if is_unread {
                        Symbol::MailOpen
                    } else {
                        Symbol::Mail
                    },
                    if is_unread {
                        mail_texts::mark_read()
                    } else {
                        mail_texts::mark_unread()
                    },
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(target) = this.toolbar_target() {
                        this.set_seen(is_unread, target, window, cx)
                    }
                })),
            )
            .child(
                Button::new("markieren") // i18n: keep — element id
                    .ghost()
                    .small()
                    .when(is_flagged, |button| {
                        button.icon(Icon::new(Symbol::StarFill).text_color(cx.theme().warning))
                    })
                    .when(!is_flagged, |button| button.icon(Symbol::Star))
                    .tooltip(if is_flagged {
                        mail_texts::unflag()
                    } else {
                        mail_texts::flag()
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.text_selection(!is_flagged, target, window, cx)
                        }
                    })),
            )
            .children(self.assistant_buttons(cx))
            .child(div().flex_1())
            .child(
                tool("schliessen", Symbol::X, mail_texts::close())
                    .on_click(cx.listener(|this, _, _window, cx| this.back(cx))),
            );

        // No padding on the column: the original view of a mail reaches to
        // the edges (as in Outlook and Thunderbird). Subject, headers and
        // texts carry the spacing themselves.
        // The message shown at the bottom: the newest, or with the newest
        // on top the oldest (#11775).
        let shown_below = match self.time_order {
            timeline::TimeOrder::OldestFirst => self.messages.last(),
            timeline::TimeOrder::NewestFirst => self.messages.first(),
        };
        let ends_in_original = self.original_view
            && shown_below.is_some_and(|last| {
                self.expanded.contains(&last.id)
                    && matches!(last.body, mail_core::Body::Html { .. })
            });
        // The items are direct children of the scrolling column, so that
        // `timeline_scroll` can scroll to one of them. Child 0 is the
        // subject, below it a summary (`assistant.rs`) — above the line, not
        // as an item on it.
        let mut content: Vec<AnyElement> = vec![
            div()
                .px_8()
                .pb_2()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_normal()
                .child(subject)
                .children(self.summary_card(cx))
                .children(self.reply_suggestion_card(cx))
                .children(self.folder_suggestion_card(cx))
                .into_any_element(),
        ];

        if self.messages.is_empty() {
            content.push(
                div()
                    .px_8()
                    .child(quiet(
                        if self.thread_loading {
                            mail_texts::loading_short()
                        } else {
                            // Not "lädt…": an empty result is a finding, not an
                            // intermediate state. Showing "lädt…" here forever makes
                            // the user wait for something that never comes.
                            mail_texts::no_messages_in_thread()
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }

        // A timeline from top to bottom (#11760, `timeline.rs`): a line
        // through the sender circles, a row for each new day.
        let bundled = (!self.bundle_open)
            .then(|| bundle(&self.messages, &self.expanded))
            .flatten();
        let items = timeline::items(&self.messages, bundled, self.time_order);
        if let Some(target) = self.scroll_target {
            self.timeline_scroll.scroll_to_top_of_item(target);
        }
        let line = cx.theme().border;
        let latest = items.len().saturating_sub(1);
        for (index, item) in items.iter().enumerate() {
            let top = index > 0;
            let bottom = index < latest;
            let element = match item {
                timeline::Item::Day(on) => timeline::rail(
                    timeline::day_row(
                        *on,
                        timeline::time_in_day_row(&self.messages, &items, index, &self.expanded),
                        cx,
                    ),
                    timeline::DAY_ROW_MIDDLE,
                    top,
                    bottom,
                    line,
                )
                .into_any_element(),
                timeline::Item::Bundle(range) => {
                    timeline::rail(self.bundle_row(range.len(), cx), 0.0, false, false, line)
                        .into_any_element()
                }
                timeline::Item::Card(position) => {
                    let message = &self.messages[*position];
                    if self.expanded.contains(&message.id) {
                        // Only the card at the bottom may fill the column
                        // down to its edge; newest first, that is not the
                        // reply target but whatever is shown last.
                        let is_last = match self.time_order {
                            timeline::TimeOrder::OldestFirst => {
                                last_id.as_ref() == Some(&message.id)
                            }
                            timeline::TimeOrder::NewestFirst => index == latest,
                        };
                        let time_above =
                            index > 0 && matches!(items[index - 1], timeline::Item::Day(_));
                        self.card_open(*position, message, is_last, time_above, (top, bottom), cx)
                            .into_any_element()
                    } else {
                        timeline::rail(
                            self.card_closed(*position, message, cx),
                            CARD_CLOSED_MIDDLE,
                            top,
                            bottom,
                            line,
                        )
                        .into_any_element()
                    }
                }
            };
            content.push(element);
        }

        if let Some(hint) = &self.hint {
            content.push(
                div()
                    .px_8()
                    .pt_3()
                    .child(quiet(hint.clone(), cx))
                    .into_any_element(),
            );
        }

        let this = cx.entity().downgrade();
        v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(sidebar)
            .child(
                v_flex()
                    .id("spalte-gespraech")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.timeline_scroll)
                    .pt_3()
                    .when(!ends_in_original, |column| column.pb_10())
                    // A press outside every original view may start a
                    // selection in the plain one: the selection in the
                    // original goes away then.
                    // Whoever scrolls or clicks decides where it stands.
                    .on_scroll(cx.listener(|this, _: &ScrollEvent, _window, _cx| {
                        this.scroll_target = None;
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.scroll_target = None;
                            this.selecting.pressed = true;
                            if !this.in_an_original(event.position) {
                                this.clear_original_selection(None, window, cx);
                            }
                        }),
                    )
                    // Released inside or outside: a drag may end anywhere.
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.offer_plain_selection(window, cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.offer_plain_selection(window, cx)),
                    )
                    .children(content)
                    .context_menu(move |menu, window, cx| {
                        let in_original = this
                            .upgrade()
                            .is_some_and(|this| this.read(cx).selection_original.is_some());
                        let plain = gpui_kit::base::TextSelection::selected_text(window, cx);
                        let flagged = in_original || !plain.trim().is_empty();
                        let this = this.clone();
                        menu.item(
                            PopupMenuItem::new(mail_texts::copy())
                                .disabled(!flagged)
                                .on_click(move |_, _, cx| {
                                    this.update(cx, |this, cx| this.copy(&plain, cx)).ok();
                                }),
                        )
                    }),
            )
            // Below the prompt the status row would only be in the way.
            .when_some(
                self.pointer_target
                    .clone()
                    .filter(|_| self.link_question.is_none()),
                |column, target| column.child(link::status_row(target, cx)),
            )
            .when_some(self.link_question.as_ref(), |column, question| {
                column.child(link::draw_prompt(question, cx))
            })
    }

    /// "3 ältere Nachrichten": read ones between the first and the last two.
    /// The timeline's line breaks here, three dots stand for what lies in
    /// between. A click dissolves the bundle for this conversation.
    fn bundle_row(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let dot = || {
            div()
                .size(px(4.0))
                .rounded_full()
                .bg(theme.muted_foreground.opacity(0.7))
        };
        let row = h_flex()
            .id("buendel")
            .h(px(32.0))
            .items_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .hover(|style| style.bg(theme.list_hover))
            .cursor_pointer()
            .child(
                v_flex()
                    .w(px(32.0 + AVATAR + 12.0))
                    .flex_shrink_0()
                    .pl(px(timeline::LINE_X - 2.0))
                    .gap(px(4.0))
                    .child(dot())
                    .child(dot())
                    .child(dot()),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .font_weight(FontWeight::MEDIUM)
                    .child(mail_texts::older_messages(count as u64))
                    .child(Icon::new(Symbol::ChevronDown).xsmall()),
            )
            .on_click(cx.listener(|this, _, _window, cx| {
                this.bundle_open = true;
                cx.notify();
            }));
        div().child(row)
    }

    /// A collapsed message: sender, start of the text, time.
    fn card_closed(&self, position: usize, message: &MessageInfo, cx: &mut Context<Self>) -> Div {
        let id = message.id.clone();
        let preview: String = message
            .body_text()
            .lines()
            .map(str::trim)
            .filter(|row| !row.is_empty() && !row.starts_with('>'))
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(160)
            .collect();
        let theme = cx.theme();
        // Unread as in the list: a dot, not only bold. It sits at the edge,
        // so that the senders stay below each other.
        let dot = h_flex()
            .absolute()
            .left(px(14.0))
            .top_0()
            .bottom_0()
            .items_center()
            .child(
                div()
                    .size(px(8.0))
                    .rounded_full()
                    .bg(theme.list_active_border),
            );
        let row = h_flex()
            .id(("zu", position))
            .relative()
            .when(message.unread, |card| card.child(dot))
            .gap_3()
            .py_2()
            .px_8()
            .items_center()
            .when(message.from_me, |card| card.bg(own_reason(cx)))
            .hover(|style| style.bg(theme.list_hover))
            .cursor_pointer()
            .child(timeline_circle(message, cx))
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .font_weight(if message.unread {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .child(name_or_address(&message.from)),
            )
            .when(message.from_me, |card| card.child(you_mark(cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .when(message.unread, |text| text.font_weight(FontWeight::BOLD))
                    .when(!message.unread, |text| {
                        text.text_color(theme.muted_foreground)
                    })
                    .child(preview),
            )
            .children(
                self.reference(position, message)
                    .map(|name| reference_mark(name, cx)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(timeline::time_of_day(message.sent_at)),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.expand(id.clone(), window, cx)));
        div().child(row)
    }

    /// An expanded message. A click on the header collapses it.
    fn card_open(
        &self,
        position: usize,
        message: &MessageInfo,
        is_last: bool,
        time_above: bool,
        (top, bottom): (bool, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        let id = message.id.clone();
        let show_quotes = self.quotes_open.contains(&message.id);
        let theme = cx.theme().colors;

        let mut recipients = Vec::new();
        if !message.to.is_empty() {
            recipients.push(mail_texts::to_recipients(address_field(&message.to)));
        }
        if !message.cc.is_empty() {
            recipients.push(mail_texts::cc_line(address_field(&message.cc)));
        }

        // Text mails stay text, HTML mails are drawn. Which form it is, the
        // core has decided.
        let is_html = matches!(message.body, mail_core::Body::Html { .. });
        let in_original = is_html && self.original_view;
        // What can be changed about the view sits in one panel behind this
        // button; closed it takes no room (#12048).
        let view_options = self.view_options(message);
        let view_button = self.view_button(position, message, &view_options, cx);
        // The first message of a day has its time beside the date.
        let time = (!time_above).then(|| {
            div()
                .pr_1()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(timeline::time_of_day(message.sent_at))
        });

        // If the column gets too narrow for name, date and buttons side by
        // side, date and buttons slip into a row of their own instead of
        // squeezing the name to nothing.
        let header = h_flex()
            .flex_wrap()
            .gap_3()
            .items_start()
            .child(timeline_circle(message, cx))
            .child(
                v_flex()
                    .id(("kopf", position))
                    .flex_1()
                    .min_w(px(120.0))
                    .gap_0p5()
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_baseline()
                            // Truncate instead of overflowing: in a narrow
                            // column the name would otherwise slide under
                            // date and buttons.
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name_or_address(&message.from)),
                            )
                            .when(message.from.name.is_some(), |row| {
                                row.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("<{}>", message.from.address)),
                                )
                            })
                            .when(message.from_me, |row| row.child(you_mark(cx)))
                            .children(
                                self.reference(position, message)
                                    .map(|name| reference_mark(name, cx)),
                            ),
                    )
                    .when(!recipients.is_empty(), |header| {
                        header.child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(recipients.join(" · ")),
                        )
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.expand(id.clone(), window, cx)),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .ml_auto()
                    .gap_1()
                    .items_center()
                    .children(time)
                    .children(view_button)
                    .child(self.message_buttons(position, message, cx)),
            );

        // Laid out like the reading view of Outlook and Thunderbird: at the
        // top the header (sender, recipients, date, buttons, attachments)
        // with spacing to the edge, below it the mail. Its original view
        // reaches to the edges of the column — no sheet, no rounding —, its
        // own background is the surface. Text and plain view stand below the
        // name, not below the avatar: that way the left edge of the text
        // forms one line across all messages.
        let indented = || div().px_8().pl(px(32.0 + AVATAR + 12.0));
        let mut preamble = v_flex().gap_3();
        let mut preamble_empty = true;

        // Subject only if it differs from the conversation's subject —
        // otherwise the same thing stands twelve times below each other.
        if self.thread_subject() != Some(message.subject.as_str()) {
            preamble_empty = false;
            preamble = preamble.child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(message.subject.clone()),
            );
        }

        // Attachments belong to the header (Outlook): below a long mail
        // nobody would see them.
        if !message.attachments.is_empty() {
            let mut attachment_row = h_flex().gap_2().flex_wrap();
            for (index, attachment) in message.attachments.iter().enumerate() {
                let for_opening = attachment.clone();
                let to_save = attachment.clone();
                attachment_row = attachment_row.child(
                    h_flex()
                        .gap_2()
                        .pl_3()
                        .pr_1()
                        .py_1()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .child(
                            Icon::new(Symbol::Paperclip)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            v_flex()
                                .max_w(px(240.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .truncate()
                                        .child(attachment.file_name.clone()),
                                )
                                .child(quiet(size_readable(attachment.size), cx)),
                        )
                        .child(
                            tool(
                                SharedString::from(format!("oeffnen-{position}-{index}")),
                                Symbol::ExternalLink,
                                mail_texts::open(),
                            )
                            .xsmall()
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.fetch_attachment(for_opening.clone(), false, window, cx)
                                },
                            )),
                        )
                        .child(
                            tool(
                                SharedString::from(format!("speichern-{position}-{index}")),
                                Symbol::Download,
                                mail_texts::save_to_downloads(),
                            )
                            .xsmall()
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.fetch_attachment(to_save.clone(), true, window, cx)
                                },
                            )),
                        ),
                );
            }
            preamble_empty = false;
            preamble = preamble.child(attachment_row);
        }

        let view_bar = self.view_bar(position, message, &view_options, cx);
        let mail = match &message.body {
            mail_core::Body::Html { .. } if in_original => v_flex()
                .w_full()
                .border_t_1()
                .border_color(theme.border)
                .when(is_last, |surface| {
                    surface
                        .flex_1()
                        .when_some(self.reason_of_the_mail(&message.id), |surface, reason| {
                            surface.bg(reason)
                        })
                })
                .child(self.draw_original(position, &message.id, cx)),
            mail_core::Body::Text { content } => {
                let content = self.version(message).unwrap_or(content);
                indented().child(self.draw_text(position, &message.id, content, show_quotes, cx))
            }
            mail_core::Body::Html { document, .. } => {
                let document = self.version_document(message).unwrap_or(document);
                indented().child(self.draw_document(
                    position,
                    &message.id,
                    document,
                    show_quotes,
                    cx,
                ))
            }
        };

        let header_part = v_flex()
            .child(div().px_8().py_2().child(header))
            .when(!preamble_empty, |card| {
                card.child(indented().pb_2().child(preamble))
            })
            // Above the mail: there it stands on the app's background and not
            // on the mail's foreign one, and with the history expanded
            // "ausblenden" stays within reach.
            .children(view_bar);
        let own = message.from_me.then(|| own_reason(cx));
        let line = theme.border;

        // In the original the mail reaches to the edges and covers the
        // line's column: the line runs through the header down to the mail
        // and starts again below it. Text and plain view leave the column
        // free, there it runs through.
        if !in_original {
            return timeline::rail(
                v_flex()
                    .when_some(own, |card, reason| card.bg(reason))
                    .child(header_part)
                    .child(mail)
                    .pb_2(),
                CARD_OPEN_MIDDLE,
                top,
                bottom,
                line,
            );
        }
        v_flex()
            .child(timeline::rail(
                header_part.when_some(own, |header, reason| header.bg(reason)),
                CARD_OPEN_MIDDLE,
                top,
                true,
                line,
            ))
            // If the conversation ends with this mail in the original, its
            // background reaches to the bottom edge of the column (Outlook,
            // Thunderbird) — otherwise a short mail would end as a surface in
            // the middle of the column, and the view would read like a card
            // again. Reply is in the header and the toolbar, not once more
            // below.
            .when(is_last, |card| card.flex_1())
            .child(mail)
            .when(!is_last, |card| card.pb_2())
    }

    /// Whom a message replies to — only if it is not the one directly above.
    /// There it goes without saying; a hint on every row would be noise. It
    /// is needed where a side branch begins.
    fn reference(&self, position: usize, message: &MessageInfo) -> Option<String> {
        let reference = message.reply_to_id.as_deref()?;
        if position > 0
            && self
                .messages
                .get(position - 1)
                .is_some_and(|preceding| preceding.id == reference)
        {
            return None;
        }
        let target = self.messages.iter().find(|other| other.id == reference)?;
        Some(if target.from_me {
            mail_texts::in_reply_to_you().to_owned()
        } else {
            mail_texts::in_reply_to(name_or_address(&target.from))
        })
    }

    /// A fold button for quoted lines.
    fn quote_button(
        &self,
        message: usize,
        group: usize,
        message_id: &str,
        rows: usize,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = message_id.to_owned();
        let button = Button::new(SharedString::from(format!("zitat-{message}-{group}")))
            .ghost()
            .xsmall()
            .icon(if is_open {
                Symbol::ChevronUp
            } else {
                Symbol::ChevronDown
            })
            .label(if is_open {
                mail_texts::hide_quote().to_owned()
            } else {
                mail_texts::show_quote_rows(rows as u64)
            })
            .on_click(cx.listener(move |this, _, _window, cx| this.toggle_quotes(id.clone(), cx)))
            .into_any_element();
        // In a row of its own, on the left — otherwise the column stretches
        // the button and the label stands in the middle of the text.
        h_flex().child(button).into_any_element()
    }

    /// A text mail. Quoted lines ("> …") are collapsed, addresses in the
    /// text are clickable.
    fn draw_text(
        &self,
        message: usize,
        message_id: &str,
        text: &str,
        show_quotes: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut column = v_flex().gap_1().text_sm();
        for (group, (quote, rows)) in line_groups(text).into_iter().enumerate() {
            let id = ElementId::from(SharedString::from(format!("text-{message}-{group}")));
            let content = rows.join("\n");
            if !quote {
                column = column.child(div().whitespace_normal().child(self.body_text(
                    id,
                    &find_links(&content),
                    cx,
                )));
                continue;
            }
            column = column.child(self.quote_button(
                message,
                group,
                message_id,
                rows.len(),
                show_quotes,
                cx,
            ));
            if show_quotes {
                column = column.child(
                    div()
                        .pl_2()
                        .border_l_2()
                        .border_color(cx.theme().border)
                        .text_color(cx.theme().muted_foreground)
                        .whitespace_normal()
                        .child(self.body_text(id, &find_links(&content), cx)),
                );
            }
        }
        column
    }

    /// Reply, reply all, forward as icons in the header of EVERY message,
    /// not only the last one. Whoever replies to the third of five means the
    /// third.
    fn message_buttons(
        &self,
        position: usize,
        message: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let button = |name: &'static str,
                      symbol: Symbol,
                      hint: &'static str,
                      kind: ComposeKind,
                      cx: &mut Context<Self>| {
            let id = message.id.clone();
            tool((name, position), symbol, hint)
                .xsmall()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_compose(kind, Some(id.clone()), None, window, cx)
                }))
        };
        // "Allen antworten" only if there is more than one person to reply
        // to. Otherwise it is the same button twice.
        let several = message.to.len() + message.cc.len() > 1;
        h_flex()
            .child(button(
                "antworten-an",
                Symbol::Reply,
                mail_texts::reply(),
                ComposeKind::Reply,
                cx,
            ))
            .when(several, |sidebar| {
                sidebar.child(button(
                    "allen-an",
                    Symbol::ReplyAll,
                    mail_texts::reply_all(),
                    ComposeKind::ReplyAll,
                    cx,
                ))
            })
            .child(button(
                "weiterleiten-an",
                Symbol::Forward,
                mail_texts::forward(),
                ComposeKind::Forward,
                cx,
            ))
    }

    /// The compose form. Stands where the conversation otherwise stands: one
    /// writes one mail after the other, not three side by side.
    fn column_compose(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(compose_form) = &self.compose else {
            return div().into_any_element();
        };
        let title = match compose_form.kind {
            ComposeKind::New => mail_texts::new_email(),
            ComposeKind::Reply => mail_texts::reply(),
            ComposeKind::ReplyAll => mail_texts::reply_all(),
            ComposeKind::Forward => mail_texts::forward(),
        };
        let sender = self
            .accounts
            .iter()
            .find(|account| account.id == compose_form.account_id)
            .map(|account| match &account.sender_name {
                Some(name) => format!("{name} <{}>", account.address),
                None => account.address.clone(),
            })
            .unwrap_or_default();

        let sidebar = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(compose_form.draft.display().map(|display| {
                // Failure must stand out; the reason is at the bottom of the form.
                match display {
                    drafts::Display::Stored => quiet(
                        match compose_form.draft.saved_at() {
                            Some(at_time) => mail_texts::saved_at_time(at_time),
                            None => display.text().to_owned(),
                        },
                        cx,
                    )
                    .text_xs(),
                    drafts::Display::NotSaved => quiet(display.text(), cx)
                        .text_xs()
                        .text_color(cx.theme().danger),
                }
            }))
            .child(
                tool("anhaengen", Symbol::Paperclip, mail_texts::attach_files())
                    .on_click(cx.listener(|this, _, window, cx| this.choose_files(window, cx))),
            )
            .child(
                tool(
                    "maske-schliessen",
                    Symbol::X,
                    mail_texts::close_stays_in_drafts(),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_compose(window, cx);
                })),
            )
            .child(
                Button::new("senden") // i18n: keep — element id
                    .primary()
                    .small()
                    .icon(Symbol::Send)
                    .loading(compose_form.running)
                    .label(if compose_form.running {
                        mail_texts::sending_ellipsis()
                    } else {
                        mail_texts::send()
                    })
                    .tooltip(mail_texts::send_with_shortcut(shortcut!("Enter")))
                    .on_click(cx.listener(|this, _, window, cx| this.send_compose(window, cx))),
            );

        let mut content = v_flex()
            .w_full()
            .children(
                self.sending_hint(cx)
                    .map(|hint| div().px_6().pt_4().child(hint)),
            )
            .child(
                drafts::header_row(mail_texts::from_label(), cx)
                    .child(div().text_sm().child(sender)),
            )
            .child(
                drafts::header_row(mail_texts::to_field(), cx)
                    .child(div().flex_1().child(drafts::header_field(&compose_form.to)))
                    .when(!compose_form.show_cc, |row| {
                        row.child(
                            Button::new("kopie-zeigen") // i18n: keep — element id
                                .ghost()
                                .xsmall()
                                .label(mail_texts::cc_label())
                                .tooltip(mail_texts::cc_tooltip())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_header_row(true, window, cx)
                                })),
                        )
                    })
                    .when(!compose_form.show_bcc, |row| {
                        row.child(
                            Button::new("blindkopie-zeigen") // i18n: keep — element id
                                .ghost()
                                .xsmall()
                                .label(mail_texts::bcc_label())
                                .tooltip(mail_texts::bcc_tooltip())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_header_row(false, window, cx)
                                })),
                        )
                    }),
            )
            .when(compose_form.show_cc, |content| {
                content.child(
                    drafts::header_row(mail_texts::cc_label(), cx)
                        .child(div().flex_1().child(drafts::header_field(&compose_form.cc))),
                )
            })
            .when(compose_form.show_bcc, |content| {
                content.child(
                    drafts::header_row(mail_texts::bcc_label(), cx).child(
                        div()
                            .flex_1()
                            .child(drafts::header_field(&compose_form.bcc)),
                    ),
                )
            })
            .child(
                drafts::header_row(mail_texts::subject(), cx).child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(drafts::header_field(&compose_form.subject)),
                ),
            );

        // Under the subject, as in Outlook and on iOS: what goes along is
        // seen before the text, not after the quote.
        if !compose_form.attachments.is_empty() {
            let chip = |name: String, size: u64, cx: &App| {
                h_flex()
                    .gap_2()
                    .pl_3()
                    .pr_1()
                    .py_1()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().secondary)
                    .child(
                        Icon::new(Symbol::Paperclip)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(div().text_sm().child(name))
                    .child(quiet(size_readable(size), cx).text_xs())
            };
            let mut attachment_row = h_flex()
                .gap_2()
                .flex_wrap()
                .px_6()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border);
            for (position, attachment) in compose_form.attachments.iter().enumerate() {
                attachment_row = attachment_row.child(
                    chip(attachment.file_name.clone(), attachment.size, cx).child(
                        Button::new(("datei-weg", position))
                            .ghost()
                            .xsmall()
                            .icon(Symbol::X)
                            .tooltip(mail_texts::remove())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove_attachment(position, window, cx)
                            })),
                    ),
                );
            }
            content = content.child(attachment_row);
        }

        let footer = h_flex()
            .flex_shrink_0()
            .h(px(36.0))
            .px_6()
            .gap_4()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(quiet(mail_texts::shortcut_sends(shortcut!("Enter")), cx).text_xs())
            .child(div().flex_1())
            .child(self.compose_format_button(compose_form, cx))
            .child(
                Button::new("verwerfen") // i18n: keep — element id
                    .ghost()
                    .xsmall()
                    .icon(Symbol::Trash)
                    .label(mail_texts::discard())
                    .on_click(cx.listener(|this, _, window, cx| this.discard_compose(window, cx))),
            );

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .key_context(drafts::CONTEXT_COMPOSE)
            .on_action(
                cx.listener(|this, _: &drafts::SendMail, window, cx| this.send_compose(window, cx)),
            )
            .child(sidebar)
            .child(content.flex_shrink_0())
            .child(self.compose_field_in_form(compose_form))
            .children(
                self.hint
                    .clone()
                    .map(|hint| div().px_6().py_1().child(quiet(hint, cx))),
            )
            .child(footer)
            .into_any_element()
    }

    /// Draws a document with GPUI's means.
    ///
    /// The mapping is deliberately plain: paragraph, heading, list item,
    /// quote, divider, image, table row. The document model knows no more,
    /// and a mail needs no more. Whatever column layout a newsletter brings
    /// becomes a sequence of blocks — readable, if not pixel-identical. That
    /// is the deliberate price for not having a browser in the window.
    /// The original view: rasterized tiles below each other, above them an
    /// invisible measuring surface. If the column's width changes, the
    /// measurement requests anew; until the new image is there, the old one
    /// stays.
    /// The color the drawn mail ends with at the bottom — its background.
    fn reason_of_the_mail(&self, message_id: &str) -> Option<Rgba> {
        self.originals
            .get(message_id)?
            .drawn
            .as_ref()?
            .reason
            .map(gpui_kit::rgb)
    }

    fn draw_original(
        &self,
        position: usize,
        message_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let original = self.originals.get(message_id);
        let requested = original.map(|original| original.requested);
        let surface = original
            .map(|original| original.surface.clone())
            .unwrap_or_default();
        let drawn = original.and_then(|original| original.drawn.as_ref());
        let images = self
            .images
            .keys()
            .filter(|(id, _)| id == message_id)
            .count();

        let this = cx.entity().downgrade();
        let mouse = this.clone();
        let mouse_id = message_id.to_owned();
        let id = message_id.to_owned();
        let measurement = canvas(
            move |bounds, window, app| {
                surface.set(bounds);
                let width = f32::from(bounds.size.width).floor();
                let scale = window.scale_factor();
                // Redraw after a light/dark switch: a mail with its own dark
                // version looks different then.
                let dark = app.theme().is_dark();
                if width >= 1.0 && requested != Some((width, scale, images, dark)) {
                    window.defer(app, move |window, app| {
                        this.update(app, |this, cx| {
                            this.request_original(id, width, scale, window, cx)
                        })
                        .ok();
                    });
                }
            },
            {
                // Movement and release in the whole window: whoever selects
                // often drags beyond the edge of the mail.
                let this = mouse.clone();
                let id = mouse_id.clone();
                move |_, _, window, _app| {
                    window.on_mouse_event({
                        let this = this.clone();
                        let id = id.clone();
                        move |event: &MouseMoveEvent, phase, window, app| {
                            if phase.bubble() {
                                this.update(app, |this, cx| {
                                    this.original_mouse_moved(id.clone(), event, window, cx)
                                })
                                .ok();
                            }
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, app| {
                        if phase.bubble() && event.button == MouseButton::Left {
                            this.update(app, |this, cx| {
                                this.original_mouse_up(id.clone(), event, window, cx)
                            })
                            .ok();
                        }
                    });
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let id = message_id.to_owned();
        let pointer = original.map(|original| &original.pointer);
        let mut surface = div()
            .id(("original", position))
            .relative()
            .w_full()
            .overflow_hidden()
            .child(measurement)
            // Hand over links, text cursor over text (#734).
            .when(pointer.is_some_and(|place| place.link.is_some()), |f| {
                f.cursor_pointer()
            })
            .when(
                pointer.is_some_and(|place| place.link.is_none() && place.text),
                |f| f.cursor_text(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.original_mouse_down(id.clone(), event, window, cx)
                }),
            );
        // The mail fills the column to the edges, on its own background
        // (#11523, formerly a rounded sheet with a border: "lenkt ab"). In
        // the dark a light mail thus stands as a light surface below the dark
        // header — as in Outlook and Thunderbird.
        surface = match drawn {
            Some(drawn) => {
                let tiles = drawn.tiles.iter().map(|(top, width, height, image)| {
                    img(ImageSource::Render(image.clone()))
                        .absolute()
                        .top(px(*top))
                        .left_0()
                        .w(px(*width))
                        .h(px(*height))
                });
                match original.filter(|original| original.too_wide()) {
                    // Wider than the column (fixed 600 points, narrow
                    // window): scroll horizontally like Thunderbird instead
                    // of cutting off. The mouse wheel stays with the column;
                    // the mail scrolls with the bar, horizontal swiping or
                    // Shift+wheel.
                    Some(original) => surface
                        .h(px(drawn.height + SCROLLBAR))
                        .child(
                            div()
                                .id(("original-rolle", position))
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .overflow_x_scroll()
                                .restrict_scroll_to_axis()
                                .track_scroll(&original.role)
                                .child(
                                    div()
                                        .relative()
                                        .flex_none()
                                        .w(px(drawn.width))
                                        .h(px(drawn.height))
                                        .children(tiles),
                                ),
                        )
                        .horizontal_scrollbar(&original.role),
                    None => surface.h(px(drawn.height)).children(tiles),
                }
            }
            None => surface
                .h(px(120.0))
                .px_8()
                .py_3()
                .child(quiet(mail_texts::drawing_ellipsis(), cx)),
        };
        surface.into_any_element()
    }

    fn draw_document(
        &self,
        message: usize,
        message_id: &str,
        document: &MailDocument,
        show_quotes: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut column = v_flex().gap_1p5().text_sm();
        // How many blocks in a row are quoted — for the label of the fold
        // button that stands in place of the first one.
        let mut quote_since: Option<usize> = None;

        for (position, block) in document.blocks.iter().enumerate() {
            let quoted = matches!(block, Block::Paragraph { quote_level, .. } if *quote_level > 0);
            if quoted && quote_since.is_none() {
                quote_since = Some(position);
                let length = document.blocks[position..]
                    .iter()
                    .take_while(|block| matches!(block, Block::Paragraph { quote_level, .. } if *quote_level > 0))
                    .count();
                column = column.child(self.quote_button(
                    message,
                    position,
                    message_id,
                    length,
                    show_quotes,
                    cx,
                ));
            } else if !quoted {
                quote_since = None;
            }
            if quoted && !show_quotes {
                continue;
            }

            let id = ElementId::from(SharedString::from(format!("block-{message}-{position}")));
            let element: AnyElement = match block {
                Block::Paragraph {
                    sections,
                    quote_level,
                } => {
                    let paragraph = self.body_text(id, sections, cx);
                    if *quote_level > 0 {
                        // Quotes are indented AND given a bar: indentation
                        // alone gets lost when skimming, and with fourfold
                        // stacked histories there is otherwise no room left.
                        div()
                            .ml(px(10.0 * (*quote_level as f32)))
                            .pl_2()
                            .border_l_2()
                            .border_color(cx.theme().border)
                            .text_color(cx.theme().muted_foreground)
                            .child(paragraph)
                            .into_any_element()
                    } else {
                        paragraph.into_any_element()
                    }
                }
                Block::Heading {
                    level: step,
                    sections,
                } => {
                    let size = match step {
                        1 => px(20.0),
                        2 => px(17.0),
                        3 => px(15.0),
                        _ => px(14.0),
                    };
                    div()
                        .text_size(size)
                        .font_weight(FontWeight::BOLD)
                        .child(self.body_text(id, sections, cx))
                        .into_any_element()
                }
                Block::ListItem {
                    sections,
                    depth: level,
                    number: index,
                } => {
                    let chars = match index {
                        Some(index) => format!("{index}."),
                        None => "•".to_owned(),
                    };
                    list_row(chars, *level as f32, self.body_text(id, sections, cx))
                        .into_any_element()
                }
                Block::Divider => div()
                    .my_1()
                    .h(px(1.0))
                    .w_full()
                    .bg(cx.theme().border)
                    .into_any_element(),
                Block::ComposeImage {
                    source,
                    old: old_result,
                } => {
                    // `cid:` images come from the mail itself and are there
                    // right away. Remote ones only if they were allowed for
                    // this message — otherwise the placeholder stays.
                    match self.images.get(&(message_id.to_owned(), source.clone())) {
                        Some(image) => img(ImageSource::Image(image.clone()))
                            .max_w(px(640.0))
                            .object_fit(ObjectFit::ScaleDown)
                            .into_any_element(),
                        None => {
                            let label = if old_result.trim().is_empty() {
                                mail_texts::image_alt_marker(short(source))
                            } else {
                                mail_texts::image_alt_marker(old_result)
                            };
                            quiet(label, cx).into_any_element()
                        }
                    }
                }
                Block::TableRow {
                    cells,
                    header_line: header_row,
                } => table_row(cells, *header_row).into_any_element(),
            };

            column = column.child(element);
        }

        column
    }

    /// A paragraph with bold, italic and links. GPUI draws it as ONE text
    /// with highlights over ranges — that keeps line wrapping and selection
    /// right across the section boundaries.
    fn body_text(
        &self,
        id: ElementId,
        sections: &[TextSection],
        cx: &mut Context<Self>,
    ) -> selectable_text::SelectableText {
        let (text, highlights, links) = compose_parts(sections, cx.theme().link);
        let (ranges, targets): (Vec<_>, Vec<_>) = links
            .into_iter()
            .map(|(range, target)| {
                let visible = text.get(range.clone()).unwrap_or_default().to_owned();
                (range, (target, visible))
            })
            .unzip();
        let targets = std::rc::Rc::new(targets);
        let order = selectable_text::order_from(&id);
        let this = cx.entity().downgrade();
        let over = this.clone();
        let over_targets = targets.clone();
        selectable_text::SelectableText::new(id, text, highlights, cx.theme().selection)
            .order(order)
            .links(
                ranges,
                move |index, window, cx| {
                    if let Some((target, visible)) = targets.get(index).cloned() {
                        this.update(cx, |this, cx| {
                            this.link_clicked(target, Some(visible), window, cx)
                        })
                        .ok();
                    }
                },
                move |index, _window, cx| {
                    let target =
                        index.and_then(|index| over_targets.get(index).map(|z| z.0.clone()));
                    over.update(cx, |this, cx| {
                        if this.pointer_target != target {
                            this.pointer_target = target;
                            cx.notify();
                        }
                    })
                    .ok();
                },
            )
    }

    /// On the right, when nothing is open.
    fn column_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("spalte-leer")
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(Symbol::Mail)
                    .with_size(px(40.0))
                    .text_color(cx.theme().border),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(mail_texts::no_conversation_selected()),
            )
            .when_some(self.hint.clone(), |column, hint| {
                column.child(div().max_w(px(480.0)).text_sm().child(hint))
            })
    }
}

/// A paragraph as one text: the text itself, its highlights and the ranges
/// that link to something.
type Composed = (
    String,
    Vec<(Range<usize>, HighlightStyle)>,
    Vec<(Range<usize>, String)>,
);

/// Joins the sections of a paragraph into one text and records which range
/// is highlighted how and where it links to.
///
/// The ranges count in BYTES, not in characters — that is how GPUI counts.
/// With umlauts in the text, a count in characters would otherwise land in
/// the middle of a character, and the text can no longer be drawn.
fn compose_parts(sections: &[TextSection], link_color: Hsla) -> Composed {
    let mut text = String::new();
    let mut highlights = Vec::new();
    let mut links = Vec::new();

    for section in sections {
        let begin = text.len();
        text.push_str(&section.text);
        let range = begin..text.len();
        if range.is_empty() {
            continue;
        }

        let mut style = HighlightStyle::default();
        if section.bold {
            style.font_weight = Some(FontWeight::BOLD);
        }
        if section.italic {
            style.font_style = Some(FontStyle::Italic);
        }
        if let Some(target) = &section.link {
            style.color = Some(link_color);
            style.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(link_color),
                wavy: false,
            });
            links.push((range.clone(), target.clone()));
        }
        if style != HighlightStyle::default() {
            highlights.push((range, style));
        }
    }

    (text, highlights, links)
}

/// All image sources of an HTML message.
/// A remote image that could be fetched from the network. Only that counts
/// as "external image not loaded": Outlook mobile, for example, sends
/// `blob:outlook-mobile-compose:///…` — a link into the memory of the phone
/// that wrote the mail. No program loads that, and "Bilder laden" would
/// promise something that does not come (#11546).
fn from_the_network(source: &str) -> bool {
    let small = source.trim_start().to_ascii_lowercase();
    small.starts_with("https://") || small.starts_with("http://")
}

fn image_sources(message: &MessageInfo) -> Vec<String> {
    match &message.body {
        mail_core::Body::Html { document, .. } => document
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::ComposeImage { source, .. } if !source.trim().is_empty() => {
                    Some(source.clone())
                }
                _ => None,
            })
            .collect(),
        mail_core::Body::Text { .. } => Vec::new(),
    }
}

/// A tile from the original view as an image for GPUI. GPUI wants BGRA,
/// vello delivers RGBA — so swap the channels. The pixels are opaque, so
/// premultiplied or not makes no difference.
fn tile_image(tile: &mail_html::Tile) -> Arc<RenderImage> {
    let mut bgra = tile.rgba.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(tile.width, tile.height, bgra)
        .unwrap_or_else(|| image::RgbaImage::new(tile.width.max(1), tile.height.max(1)));
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// Take the images of an old rendering out of graphics memory. GPUI keeps
/// every `RenderImage` in the atlas until it is released explicitly —
/// otherwise the atlas grows by a whole mail with every drag on the window.
fn allow_images(drawn: Option<Drawn>, window: &mut Window, cx: &mut App) {
    for (_, _, _, image) in drawn.into_iter().flat_map(|drawn| drawn.tiles) {
        cx.drop_image(image, Some(window));
    }
}

fn image_format(media_type: &str) -> Option<ImageFormat> {
    Some(match media_type.to_ascii_lowercase().as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" | "image/pjpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/svg+xml" => ImageFormat::Svg,
        "image/bmp" => ImageFormat::Bmp,
        "image/tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

/// Split text into groups: contiguous quoted lines ("> …") and everything
/// in between. Empty lines at the edge of a group are dropped.
fn line_groups(text: &str) -> Vec<(bool, Vec<&str>)> {
    let mut groups: Vec<(bool, Vec<&str>)> = Vec::new();
    for row in text.trim_end().lines() {
        let quote = row.trim_start().starts_with('>');
        match groups.last_mut() {
            Some((kind, rows)) if *kind == quote => rows.push(row),
            // An empty line in the middle of a quote does not end it.
            Some((true, rows)) if row.trim().is_empty() => rows.push(row),
            _ => groups.push((quote, vec![row])),
        }
    }
    for (_, rows) in &mut groups {
        while rows.last().is_some_and(|row| row.trim().is_empty()) {
            rows.pop();
        }
        while rows.first().is_some_and(|row| row.trim().is_empty()) {
            rows.remove(0);
        }
    }
    groups.retain(|(_, rows)| !rows.is_empty());
    groups
}

/// Mark addresses in a text as links.
fn find_links(text: &str) -> Vec<TextSection> {
    let mut sections = Vec::new();
    let mut rest = text;
    while let Some(begin) = ["https://", "http://", "mailto:"]
        .iter()
        .filter_map(|prefix| rest.find(prefix))
        .min()
    {
        if begin > 0 {
            sections.push(TextSection {
                text: rest[..begin].to_owned(),
                bold: false,
                italic: false,
                link: None,
            });
        }
        let tail = &rest[begin..];
        let mut length = tail
            .find(|chars: char| chars.is_whitespace() || matches!(chars, '<' | '>' | '"'))
            .unwrap_or(tail.len());
        // Punctuation at the end belongs to the sentence, not the address.
        while length > 0 && tail[..length].ends_with(['.', ',', ';', ':', ')', '!', '?']) {
            length -= 1;
        }
        let address = &tail[..length];
        sections.push(TextSection {
            text: address.to_owned(),
            bold: false,
            italic: false,
            link: Some(address.to_owned()),
        });
        rest = &tail[length..];
        if length == 0 {
            sections.push(TextSection {
                text: rest.to_owned(),
                bold: false,
                italic: false,
                link: None,
            });
            return sections;
        }
    }
    if !rest.is_empty() {
        sections.push(TextSection {
            text: rest.to_owned(),
            bold: false,
            italic: false,
            link: None,
        });
    }
    sections
}

/// Catches an open conversation up to the core's state and names the
/// messages that were added.
///
/// New ones go to the end, even if their date is older: pushed in between,
/// they would shift the text being read. On the next opening they are in
/// date order. Of existing ones only the flag changes — the body of a mail
/// does not change.
///
/// If nothing of what is shown is in the folder any more (archived or
/// deleted elsewhere), it stays: nobody has the text they are reading
/// pulled away.
/// Which collapsed messages are grouped as "N ältere": in a run of
/// collapsed messages after the first, all but the last two — and only if
/// there are at least two. The first stays visible (how did it start?), the
/// last two before the open one too (what does it reply to?).
fn bundle(messages: &[MessageInfo], expanded: &HashSet<String>) -> Option<std::ops::Range<usize>> {
    let mut start = None;
    for (position, message) in messages.iter().enumerate().skip(1) {
        let closed = !expanded.contains(&message.id);
        match (closed, start) {
            (true, None) => start = Some(position),
            (false, Some(begin)) => {
                if position - begin >= 4 {
                    return Some(begin..position - 2);
                }
                start = None;
            }
            _ => {}
        }
    }
    let begin = start?;
    (messages.len() - begin >= 4).then(|| begin..messages.len() - 2)
}

/// The folded versions of an HTML mail as a document (plain view): without
/// history, without history and signature.
fn folded_documents(
    messages: &[MessageInfo],
) -> HashMap<String, (Option<MailDocument>, Option<MailDocument>)> {
    messages
        .iter()
        .filter(|message| matches!(message.body, mail_core::Body::Html { .. }))
        .filter_map(|message| {
            let quote_fold = message.quote_fold.as_ref()?;
            let parsed =
                |html: &Option<String>| html.as_deref().map(mail_core::document::from_html);
            Some((
                message.id.clone(),
                (
                    parsed(&quote_fold.without_quote),
                    parsed(&quote_fold.without_signature),
                ),
            ))
        })
        .collect()
}

fn catch_up_messages(is_open: &mut Vec<MessageInfo>, fresh: Vec<MessageInfo>) -> Vec<String> {
    let stays = |id: &str| fresh.iter().any(|message| message.id == id);
    if !is_open.is_empty() && !is_open.iter().any(|message| stays(&message.id)) {
        return Vec::new();
    }
    is_open.retain(|message| stays(&message.id));
    let mut new_items = Vec::new();
    for message in fresh {
        match is_open
            .iter_mut()
            .find(|old_ones| old_ones.id == message.id)
        {
            Some(old_ones) => {
                old_ones.unread = message.unread;
                // A new message can prove what was not proven before; the
                // core computes the fold over the whole conversation.
                old_ones.quote_fold = message.quote_fold;
                old_ones.reply_to_id = message.reply_to_id;
            }
            None => {
                new_items.push(message.id.clone());
                is_open.push(message);
            }
        }
    }
    // Own replies from "Gesendet" often arrive later, but are older than the
    // last message. Stable: equal times keep their order.
    is_open.sort_by_key(|message| message.sent_at);
    new_items
}

/// What "Antworten" refers to: the last expanded message; if all are
/// collapsed, the last one.
fn reply_target<'a>(
    messages: &'a [MessageInfo],
    expanded: &HashSet<String>,
) -> Option<&'a MessageInfo> {
    messages
        .iter()
        .rev()
        .find(|message| expanded.contains(&message.id))
        .or_else(|| messages.last())
}

/// The same hit: the same conversation in the same folder.
fn same_hit(a: &SearchHit, b: &SearchHit) -> bool {
    a.folder_id == b.folder_id && a.row.thread_id == b.row.thread_id
}

/// Merges an open hit list with a new search: content from the new one, the
/// order of those already shown from the old one. New hits are added by
/// date — so fresh mail at the top.
fn merge_hits(old_result: &[SearchHit], new: Vec<SearchHit>) -> Vec<SearchHit> {
    let (mut known, also): (Vec<_>, Vec<_>) = new
        .into_iter()
        .partition(|hits| old_result.iter().any(|old_hit| same_hit(old_hit, hits)));

    // The date under which a hit stands where it stands. If mail just came
    // into its conversation, its own date is newer than its place.
    let mut list: Vec<(i64, SearchHit)> = Vec::with_capacity(known.len() + also.len());
    for old_hit in old_result {
        if let Some(position) = known.iter().position(|t| same_hit(old_hit, t)) {
            list.push((old_hit.row.last_message_at, known.swap_remove(position)));
        }
    }
    for hits in also {
        let date = hits.row.last_message_at;
        let position = list
            .iter()
            .position(|(room, _)| *room < date)
            .unwrap_or(list.len());
        list.insert(position, (date, hits));
    }
    list.into_iter().map(|(_, hits)| hits).collect()
}

/// By how many rows the hit at position `topmost` has moved. If it no
/// longer exists, the next one below that is still there counts.
fn rows_moved(old_result: &[SearchHit], new: &[SearchHit], topmost: usize) -> isize {
    (topmost..old_result.len())
        .find_map(|position| {
            new.iter()
                .position(|hits| same_hit(hits, &old_result[position]))
                // The next one moves into the place of the vanished one.
                .map(|now| now as isize - topmost as isize)
        })
        .unwrap_or(0)
}

fn name_or_address(address: &Address) -> String {
    address
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| address.address.clone())
}

/// The full date for the header of an opened message.
fn timestamp_long(milliseconds: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_millis_opt(milliseconds)
        .single()
        .map(|time| time.format(mail_texts::date_pattern_header()).to_string())
        .unwrap_or_default()
}

/// The download folder from `user-dirs.dirs`, otherwise `~/Downloads`.
fn download_dir() -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
    let config = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".config"))
        .join("user-dirs.dirs");
    if let Ok(content) = std::fs::read_to_string(config) {
        for row in content.lines() {
            if let Some(value) = row.trim().strip_prefix("XDG_DOWNLOAD_DIR=") {
                let value = value.trim().trim_matches('"');
                let path = match value.strip_prefix("$HOME") {
                    Some(rest) => home.join(rest.trim_start_matches('/')),
                    None => PathBuf::from(value),
                };
                if path.is_absolute() {
                    return path;
                }
            }
        }
    }
    home.join("Downloads")
}

/// Opened attachments. On the Mac under `~/Library/Caches`, where the
/// system may clean up by itself.
fn cache() -> PathBuf {
    std::env::var("XDG_CACHE_HOME")
        .map(|basis| PathBuf::from(basis).join("rustymail"))
        .unwrap_or_else(|_| {
            let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
            if cfg!(target_os = "macos") {
                home.join("Library/Caches/RustyMail")
            } else {
                home.join(".cache/rustymail")
            }
        })
        .join("anhaenge")
}

/// A folder name from an id that contains slashes.
fn folder_name(id: &str) -> String {
    id.chars()
        .map(|chars| {
            if chars.is_ascii_alphanumeric() || chars == '-' {
                chars
            } else {
                '_'
            }
        })
        .take(96)
        .collect()
}

/// "datei.pdf" — or "datei (2).pdf" if that already exists. Nothing is
/// overwritten.
fn free_name(folder: &Path, file_name: &str) -> PathBuf {
    let first_one = folder.join(file_name);
    if !first_one.exists() {
        return first_one;
    }
    let (base, extension) = match file_name.rsplit_once('.') {
        Some((base, extension)) if !base.is_empty() => (base, format!(".{extension}")),
        _ => (file_name, String::new()),
    };
    (2..)
        .map(|index| folder.join(format!("{base} ({index}){extension}")))
        .find(|path| !path.exists())
        .unwrap_or(first_one)
}

/// System folders are named differently by every provider ("Sent Items",
/// "Gesendete Objekte", "[Gmail]/Sent Mail"). The app names them uniformly;
/// only custom folders keep their name.
fn folder_display_name(folder: &FolderInfo) -> String {
    mail_core::folder_display_name(folder.role.clone(), folder.label.clone())
}

fn folder_icon(role: &FolderRole) -> Symbol {
    match role {
        FolderRole::Inbox => Symbol::Inbox,
        FolderRole::Drafts => Symbol::FilePen,
        FolderRole::Sent => Symbol::Send,
        FolderRole::Archive => Symbol::Archive,
        FolderRole::Spam => Symbol::OctagonAlert,
        FolderRole::Trash => Symbol::Trash,
        FolderRole::Snoozed => Symbol::AlarmClock,
        FolderRole::Other => Symbol::Folder,
    }
}

fn folder_rank(role: &FolderRole) -> u8 {
    match role {
        FolderRole::Inbox => 0,
        FolderRole::Drafts => 1,
        FolderRole::Sent => 2,
        FolderRole::Archive => 3,
        FolderRole::Snoozed => 4,
        FolderRole::Spam => 5,
        FolderRole::Trash => 6,
        FolderRole::Other => 7,
    }
}

/// A list with a scrollbar at its right edge that is always there, not only
/// while scrolling (Bastian, 24.12.2026): it shows where one is among the
/// rows loaded so far and can be dragged and clicked. It lies over the right
/// padding of the rows (16 px, as wide as the bar) and so covers nothing.
fn with_scrollbar(id: &'static str, list: AnyElement, handle: &UniformListScrollHandle) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(list)
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(handle)
                    .id(id)
                    .mode(ScrollbarMode::Always),
            ),
        )
}

/// A button with only an icon, for toolbars. The label is in the tooltip
/// that appears on hover.
fn tool(id: impl Into<ElementId>, symbol: Symbol, hint: &'static str) -> Button {
    Button::new(id).ghost().small().icon(symbol).tooltip(hint)
}

/// The sender avatar: initials in a circle. The color follows from the name,
/// so that the same sender has the same one throughout the timeline and two
/// different ones can be told apart at a glance.
fn sender_avatar(name: &str, size: f32, dark: bool) -> Div {
    let initials: String = name
        .split(|chars: char| chars.is_whitespace() || chars == '.' || chars == '@')
        .filter_map(|part| part.chars().find(|chars| chars.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    let tone = name.bytes().fold(0u32, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte as u32)
    }) % 360;
    let tone = tone as f32 / 360.0;
    div()
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        // Dark: deep circle, light text. Light the other way round — a pale
        // circle with strong text in the same hue.
        .when(dark, |image| {
            image
                .bg(hsla(tone, 0.38, 0.30, 1.0))
                .text_color(hsla(tone, 0.70, 0.86, 1.0))
        })
        .when(!dark, |image| {
            image
                .bg(hsla(tone, 0.55, 0.88, 1.0))
                .text_color(hsla(tone, 0.60, 0.25, 1.0))
        })
        .text_size(px(size * 0.38))
        .font_weight(FontWeight::SEMIBOLD)
        .child(initials)
}

/// A vertical bar between groups of a toolbar.
fn separator_line(cx: &App) -> Div {
    div().mx_1().w(px(1.0)).h(px(18.0)).bg(cx.theme().border)
}

/// Text pieces from the search as one text with highlights. Only the UI
/// computes the ranges — in bytes, as GPUI wants them; only pieces cross
/// the boundary to the core.
fn highlighted(pieces: &[TextPiece], style: HighlightStyle) -> StyledText {
    let mut text = String::new();
    let mut ranges = Vec::new();
    for piece in pieces {
        let begin = text.len();
        text.push_str(&piece.text);
        if piece.highlighted {
            ranges.push((begin..text.len(), style));
        }
    }
    StyledText::new(text).with_highlights(ranges)
}

/// How many messages a conversation has, right after the names (#11760) —
/// including the own replies, as many as the reading view shows. For a
/// single one nothing is shown.
fn count_badge(count: u32, theme: &Theme) -> Div {
    div()
        .flex_shrink_0()
        .min_w(px(18.0))
        .px_1()
        .flex()
        .justify_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .text_color(theme.secondary_foreground)
        .font_weight(FontWeight::MEDIUM)
        .child(count.to_string())
}

/// In front of the names: the last message from somebody else already has a
/// reply (#11834). Whether that is so, the core decides.
fn answered_icon(position: usize) -> impl IntoElement {
    div()
        .id(("beantwortet", position))
        .flex_shrink_0()
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(mail_texts::answered()).build(window, cx)
        })
        .child(Icon::new(Symbol::Reply).xsmall())
}

/// The circle of a message in the timeline. Own ones carry a ring in the
/// color that means "own or selected" in this app.
fn timeline_circle(message: &MessageInfo, cx: &App) -> Div {
    let circle = sender_avatar(
        &name_or_address(&message.from),
        AVATAR,
        cx.theme().is_dark(),
    );
    if message.from_me {
        circle
            .border_2()
            .border_color(cx.theme().primary.opacity(0.55))
    } else {
        circle
    }
}

/// The background of own messages in the timeline: a hint of the color of
/// "Du".
fn own_reason(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme
        .primary
        .opacity(if theme.is_dark() { 0.07 } else { 0.045 })
}

/// "Du" on own messages — in the color that means "own or selected" in this
/// app.
fn you_mark(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_shrink_0()
        .px_1()
        .rounded_sm()
        .border_1()
        .border_color(theme.primary.opacity(0.4))
        .bg(theme.primary.opacity(0.12))
        .text_xs()
        .text_color(theme.link)
        .child(mail_texts::you_short())
}

/// "↩ auf Jana Albrecht": where a side branch starts.
fn reference_mark(text: String, cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .gap_1()
        .items_center()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(Symbol::Reply).xsmall())
        .child(text)
}

fn quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Shorten long addresses, so that a line stays one line.
fn short(text: &str) -> String {
    if text.chars().count() <= 48 {
        return text.to_owned();
    }
    let begin: String = text.chars().take(45).collect();
    format!("{begin}…")
}

/// Write bytes the way a human reads them, with the decimal sign of the
/// app's language ("1,5 kB" / "1.5 kB"). The units are the same in both.
fn size_readable(bytes: u64) -> String {
    size_readable_in(mail_texts::language(), bytes)
}

fn size_readable_in(language: mail_texts::Language, bytes: u64) -> String {
    let one_decimal = |value: f64| {
        let text = format!("{value:.1}");
        match language {
            mail_texts::Language::German => text.replace('.', ","),
            mail_texts::Language::English => text,
        }
    };
    match bytes {
        0..=999 => format!("{bytes} B"), // i18n: keep — a unit, the same in both languages
        1_000..=999_999 => format!("{} kB", one_decimal(bytes as f64 / 1_000.0)), // i18n: keep — unit
        _ => format!("{} MB", one_decimal(bytes as f64 / 1_000_000.0)), // i18n: keep — unit
    }
}

/// Unix milliseconds as local time. Today only the time of day, this year
/// day and month, before that the full date — that way a dense list holds
/// more rows without losing information.
fn timestamp(milliseconds: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};

    let Some(time) = Local.timestamp_millis_opt(milliseconds).single() else {
        return String::new();
    };
    let today = Local::now();

    if time.date_naive() == today.date_naive() {
        time.format("%H:%M").to_string()
    } else if time.year() == today.year() {
        time.format(mail_texts::date_pattern_list_this_year())
            .to_string()
    } else {
        time.format(mail_texts::date_pattern_list_older())
            .to_string()
    }
}

/// A list item of the plain view: the marker, next to it the text.
///
/// `min_w_0` is the point: without it a child of a flex row never gets
/// narrower than its text on ONE line, and that runs out on the right.
fn list_row(chars: String, level: f32, text: impl IntoElement) -> Div {
    h_flex()
        .items_start()
        .gap_1p5()
        .ml(px(12.0 * level))
        .child(div().flex_shrink_0().child(chars))
        .child(div().flex_1().min_w_0().child(text))
}

/// Up to this many characters a table cell keeps its own width.
const SHORT_CELL: usize = 24;

/// A table row of the plain view. Short cells ("40 €") stay as wide as they
/// are; long ones share the rest and wrap within it. If even that does not
/// fit side by side, cells slip into the next line.
fn table_row(cells: &[String], header_row: bool) -> Div {
    let mut row = h_flex().items_start().flex_wrap().gap_x_3();
    for cell in cells {
        let short = cell.chars().count() <= SHORT_CELL;
        row = row.child(
            div()
                .max_w_full()
                .map(|cell| {
                    if short {
                        cell.flex_shrink_0()
                    } else {
                        cell.flex_1().min_w(px(160.0))
                    }
                })
                .when(header_row, |cell| cell.font_weight(FontWeight::BOLD))
                .child(cell.clone()),
        );
    }
    row
}

/// The job for the renderer for the original view of a mail.
fn original_job(
    html: String,
    width: f32,
    scale: f32,
    images: HashMap<String, Arc<Vec<u8>>>,
    dark: bool,
    mail_font: &mail_html::DefaultFont,
) -> mail_html::RenderRequest {
    mail_html::RenderRequest {
        html: Arc::from(html),
        width,
        scale,
        images,
        dark,
        // Spacing to the column's edge as in the webmailer (#11580).
        margin: mail_html::MARGIN,
        // The choice from the settings (#11585).
        default_font: mail_font.clone(),
    }
}

/// Where the local database lives. On the desktop the app may choose;
/// on mobile the platform assigns the directory, which is why the core takes
/// it as a parameter and never determines it itself.
///
/// On the Mac it belongs in `~/Library/Application Support` — Time Machine
/// looks there, and a user who removes an app cleans up there. A set
/// `XDG_DATA_HOME` applies there too, so that test runs get their own
/// directory.
fn data_dir() -> String {
    std::env::var("XDG_DATA_HOME")
        .map(|basis| format!("{basis}/rustymail"))
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
            if cfg!(target_os = "macos") {
                format!("{home}/Library/Application Support/RustyMail")
            } else {
                format!("{home}/.local/share/rustymail")
            }
        })
}

#[cfg(test)]
mod stored_before_r4;
mod writing_assistant;

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings its own `test` macro (for tests in a window).
    // Through `super::*` it shadows the ordinary `#[test]` here, and the
    // build fails at a recursion limit instead of with an understandable
    // message.
    use core::prelude::v1::test;

    /// Every key can be bound. `KeyBinding::new` aborts on a shortcut GPUI
    /// does not know — otherwise only at app startup, on the Mac only there
    /// (`secondary-f`, 18.12.2026).
    #[test]
    fn every_key_can_be_bound() {
        assert_eq!(mailbox_keys().len(), 9);
        assert!(editor::keys().len() >= 45);
        assert_eq!(
            ctrl!("f"),
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            }
        );
        assert_eq!(
            shortcut!("B"),
            if cfg!(target_os = "macos") {
                "⌘B"
            } else {
                "Strg+B"
            }
        );
    }

    /// Outlook mobile sends its signature as a `blob:` link (#11546). That is
    /// not an "external image" that could be loaded after consent.
    #[test]
    fn only_http_images_count_as_loadable_from_the_network() {
        for source in [
            "https://x.example/a.png",
            "HTTP://x.example/a.png",
            " http://x.example/a",
        ] {
            assert!(from_the_network(source), "{source}");
        }
        for source in [
            "blob:outlook-mobile-compose:///81a5c298",
            "cid:logo@x",
            "data:image/png;base64,iVBO",
            "file:///C:/Users/x/bild.png",
            "Signatur-Dateien/image001.png",
            "",
        ] {
            assert!(!from_the_network(source), "{source}");
        }
    }

    /// The font choice from the settings goes with every job to the renderer
    /// (#11585).
    #[test]
    fn original_job_carries_the_mail_font() {
        let default = mail_html::DefaultFont {
            generic_family: mail_html::GenericFamily::Serif,
            font: Some("Noto Serif".to_owned()),
        };
        let job = original_job(
            "<p>x</p>".to_owned(),
            300.0,
            1.0,
            HashMap::new(),
            false,
            &default,
        );
        assert_eq!(job.default_font, default);
        assert_eq!(job.margin, mail_html::MARGIN);
    }

    #[test]
    fn color_mode_survives_save_and_read() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-farbmodus-{}", std::process::id()));
        let file = folder.join("tief").join("darstellung");
        // First start: nothing saved.
        assert_eq!(ColorMode::read_from(&file), ColorMode::System);
        for (mode, _) in ColorMode::all() {
            mode.save_to(&file).unwrap();
            assert_eq!(ColorMode::read_from(&file), mode);
        }
        assert!(!file.with_extension("neu").exists());
        std::fs::write(&file, "lila").unwrap();
        assert_eq!(ColorMode::read_from(&file), ColorMode::System);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn color_mode_follows_the_system_only_when_chosen() {
        use WindowAppearance::{Dark, Light};
        assert_eq!(ColorMode::Light.resolved(Dark), ThemeMode::Light);
        assert_eq!(ColorMode::Dark.resolved(Light), ThemeMode::Dark);
        assert_eq!(ColorMode::System.resolved(Light), ThemeMode::Light);
        assert_eq!(ColorMode::System.resolved(Dark), ThemeMode::Dark);
    }

    fn message(id: &str, unread: bool) -> MessageInfo {
        MessageInfo {
            id: id.to_owned(),
            thread_id: "t".into(),
            subject: "Angebot".into(),
            from: Address {
                name: None,
                address: "a@beispiel.example".into(),
            },
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            sent_at: 0,
            unread,
            body: mail_core::Body::Text {
                content: format!("Text {id}"),
            },
            attachments: Vec::new(),
            from_me: false,
            reply_to_id: None,
            quote_fold: None,
        }
    }

    fn ids(messages: &[MessageInfo]) -> Vec<&str> {
        messages.iter().map(|n| n.id.as_str()).collect()
    }

    fn thread_with(count: usize) -> Vec<MessageInfo> {
        (1..=count)
            .map(|position| message(&position.to_string(), false))
            .collect()
    }

    fn is_open(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn between_the_first_and_the_last_two_it_bundles() {
        // 1 collapsed · 2 3 4 5 bundled · 6 7 collapsed · 8 open
        assert_eq!(bundle(&thread_with(8), &is_open(&["8"])), Some(1..5));
    }

    /// Counter-check: two or three collapsed ones are read faster than a
    /// bundle is opened.
    #[test]
    fn short_stretches_stay_single() {
        assert_eq!(bundle(&thread_with(4), &is_open(&["4"])), None);
        assert_eq!(bundle(&thread_with(5), &is_open(&["5"])), None);
        assert_eq!(bundle(&thread_with(6), &is_open(&["6"])), Some(1..3));
    }

    /// An open (unread) message in the middle splits the run: it stays
    /// visible, only what comes before it is bundled.
    #[test]
    fn an_open_message_breaks_the_bundle() {
        let messages = thread_with(10);
        assert_eq!(bundle(&messages, &is_open(&["7", "10"])), Some(1..4));
        assert_eq!(bundle(&messages, &is_open(&["4", "10"])), Some(4..7));
    }

    #[test]
    fn an_own_reply_from_sent_moves_into_its_place() {
        let with_time = |id: &str, time: i64| MessageInfo {
            sent_at: time,
            ..message(id, false)
        };
        let mut is_open = vec![with_time("1", 10), with_time("3", 30)];
        let new_items = catch_up_messages(
            &mut is_open,
            vec![with_time("1", 10), with_time("2", 20), with_time("3", 30)],
        );
        assert_eq!(new_items, ["2"]);
        assert_eq!(ids(&is_open), ["1", "2", "3"]);
    }

    /// The core computes the fold over the whole conversation; when a
    /// message is added, the fold of an old one can change.
    #[test]
    fn a_new_fold_replaces_the_old() {
        let mut is_open = vec![message("1", false)];
        let quote_fold = mail_core::QuoteFold {
            without_quote: Some("kurz".into()),
            quoted_count: 1,
            ..Default::default()
        };
        let fresh = MessageInfo {
            quote_fold: Some(quote_fold.clone()),
            ..message("1", false)
        };
        catch_up_messages(&mut is_open, vec![fresh]);
        assert_eq!(is_open[0].quote_fold, Some(quote_fold));
    }

    #[test]
    fn a_new_message_arrives_unread_at_the_end_of_the_open_thread() {
        let mut is_open = vec![message("1", false), message("3", false)];
        // The core sorts by date: "2" carries an older one than "3".
        let new_items = catch_up_messages(
            &mut is_open,
            vec![message("1", false), message("2", true), message("3", false)],
        );
        assert_eq!(new_items, ["2"]);
        assert_eq!(ids(&is_open), ["1", "3", "2"]);
        assert!(is_open[2].unread);
        assert!(!is_open[0].unread && !is_open[1].unread);

        // The same a second time: nothing new, nothing shifted.
        let fresh = is_open.clone();
        assert!(catch_up_messages(&mut is_open, fresh).is_empty());
        assert_eq!(ids(&is_open), ["1", "3", "2"]);
    }

    #[test]
    fn flags_catch_up_and_vanished_ones_drop_out() {
        let mut is_open = vec![message("1", false), message("2", true)];
        catch_up_messages(&mut is_open, vec![message("2", false)]);
        assert_eq!(ids(&is_open), ["2"]);
        assert!(!is_open[0].unread);

        // The whole conversation is gone: the text being looked at stays.
        assert!(catch_up_messages(&mut is_open, Vec::new()).is_empty());
        assert_eq!(ids(&is_open), ["2"]);
    }

    #[test]
    fn reply_means_the_last_expanded_not_the_unseen() {
        let messages = [message("1", false), message("2", false), message("3", true)];
        let target = |is_open: &[&str]| {
            let is_open: HashSet<String> = is_open.iter().map(|id| id.to_string()).collect();
            reply_target(&messages, &is_open).map(|n| n.id.clone())
        };
        assert_eq!(target(&["1", "2"]).as_deref(), Some("2"));
        assert_eq!(target(&["2", "3"]).as_deref(), Some("3"));
        assert_eq!(target(&[]).as_deref(), Some("3"));
    }

    fn hits(thread: &str, date: i64) -> SearchHit {
        SearchHit {
            folder_id: "k/INBOX".into(),
            folder_path: "INBOX".into(),
            subject: Vec::new(),
            row: ThreadSummary {
                thread_id: thread.to_owned(),
                subject: String::new(),
                participants: Vec::new(),
                preview: String::new(),
                last_message_at: date,
                count: 1,
                unread: false,
                flagged: false,
                answered: false,
                has_attachment: false,
                snoozed_until: None,
                sender_avatar: None,
            },
            snippet: Vec::new(),
        }
    }

    fn threads(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|t| t.row.thread_id.as_str()).collect()
    }

    #[test]
    fn new_hits_by_date_existing_ones_stay() {
        let old_result = [hits("a", 50), hits("b", 40), hits("c", 30)];
        // "c" got a reply and would now be in front, "neu" is fresh, "alt"
        // was found afterwards, "b" is deleted.
        let list = merge_hits(
            &old_result,
            vec![
                hits("neu", 70),
                hits("c", 60),
                hits("a", 50),
                hits("alt", 35),
            ],
        );
        assert_eq!(threads(&list), ["neu", "a", "alt", "c"]);
        assert_eq!(list[3].row.last_message_at, 60, "content is the new one");
    }

    #[test]
    fn the_same_thread_in_two_folders_stays_two_hits() {
        let mut archive = hits("a", 50);
        archive.folder_id = "k/Archiv".into();
        let list = merge_hits(&[hits("a", 50)], vec![archive.clone(), hits("a", 50)]);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].folder_id, "k/INBOX");
    }

    #[test]
    fn scrolling_follows_the_topmost_visible_hit() {
        let old_result = [hits("a", 50), hits("b", 40), hits("c", 30)];
        let add_on_top = [hits("n", 60), hits("a", 50), hits("b", 40), hits("c", 30)];
        assert_eq!(rows_moved(&old_result, &add_on_top, 1), 1);
        let a_gone = [hits("b", 40), hits("c", 30)];
        assert_eq!(rows_moved(&old_result, &a_gone, 1), -1);
        // The topmost itself is gone: "c" moves into its place.
        let b_gone = [hits("a", 50), hits("c", 30)];
        assert_eq!(rows_moved(&old_result, &b_gone, 1), 0);
        assert_eq!(rows_moved(&old_result, &[], 1), 0);
    }

    fn section(text: &str, bold: bool, link: Option<&str>) -> TextSection {
        TextSection {
            text: text.to_owned(),
            bold,
            italic: false,
            link: link.map(str::to_owned),
        }
    }

    /// GPUI counts ranges in bytes. With umlauts before a highlight, a count
    /// in characters lands in the middle of a character — then the text does
    /// not draw, or the highlight is shifted.
    #[test]
    fn ranges_count_in_bytes_even_after_umlauts() {
        let color = Hsla::default();
        let (text, highlights, links) = compose_parts(
            &[
                section("Grüße an ", false, None),
                section("Jürgen", true, None),
                section(" — hier: ", false, None),
                section("Übersicht", false, Some("https://example.org/ü")),
            ],
            color,
        );

        assert_eq!(text, "Grüße an Jürgen — hier: Übersicht");
        assert_eq!(highlights.len(), 2, "bold and link, nothing else");
        assert_eq!(&text[highlights[0].0.clone()], "Jürgen");
        assert_eq!(highlights[0].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(links.len(), 1);
        assert_eq!(&text[links[0].0.clone()], "Übersicht");
        assert_eq!(links[0].1, "https://example.org/ü");
    }

    #[test]
    fn empty_sections_leave_no_empty_ranges() {
        let (_, highlights, links) = compose_parts(
            &[section("", true, Some("x")), section("Text", false, None)],
            Hsla::default(),
        );
        assert!(highlights.is_empty());
        assert!(links.is_empty());
    }

    /// Creates an account against the local GreenMail container — in the
    /// REAL data directory and the REAL keyring, so that the app has
    /// something to show at the next start.
    ///
    /// This is not a check but a tool: a window cannot be clicked from here,
    /// and an account that is already there makes the path visible without
    /// a click.
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support \
    ///     -- --ignored create_demo_account --nocapture
    /// ```
    fn form(protocol: MailProtocol) -> Form {
        Form {
            protocol,
            tls_mode: TlsMode::Tls,
            label: String::new(),
            sender_name: "  ".into(),
            address: " post@beispiel.example ".into(),
            host: "mail.beispiel.example".into(),
            port: String::new(),
            username: String::new(),
            password: "geheim".into(),
            smtp_host: "smtp.beispiel.example".into(),
            smtp_port: "465".into(),
            jmap_session: String::new(),
        }
    }

    /// A new account is private in the core already, and an account whose
    /// area nobody touched keeps what is stored.
    #[test]
    fn only_a_changed_area_is_written() {
        let mut new = Settings::new(None);
        assert_eq!(new.area, AccountArea::Private);
        assert_eq!(new.changed_area(), None);
        new.area = AccountArea::Business;
        assert_eq!(new.changed_area(), Some(AccountArea::Business));

        let mut existing = Settings::new(Some("a".into()));
        existing.area = AccountArea::Business;
        existing.saved_area = AccountArea::Business;
        assert_eq!(existing.changed_area(), None);
        existing.area = AccountArea::Private;
        assert_eq!(existing.changed_area(), Some(AccountArea::Private));
    }

    #[test]
    fn starttls_applies_on_an_own_port_too_but_never_for_jmap() {
        let mut imap = form(MailProtocol::Imap);
        imap.tls_mode = TlsMode::Starttls;
        imap.port = "3143".into();
        let draft = imap.to_draft(AuthMethod::Password).expect("draft");
        assert_eq!(draft.connection.tls_mode, TlsMode::Starttls);
        assert_eq!(draft.connection.port, 3143);

        let mut jmap = form(MailProtocol::Jmap);
        jmap.tls_mode = TlsMode::Starttls;
        let draft = jmap.to_draft(AuthMethod::Password).expect("draft");
        assert_eq!(draft.connection.tls_mode, TlsMode::Tls);
    }

    #[test]
    fn jmap_accounts_carry_no_smtp_values_and_take_443() {
        let draft = form(MailProtocol::Jmap)
            .to_draft(AuthMethod::Password)
            .expect("draft");
        assert_eq!(draft.connection.port, 443);
        assert_eq!(draft.connection.smtp_host, None);
        assert_eq!(draft.connection.smtp_port, None);
        assert_eq!(draft.sender_name, None, "an empty name is no name");
        assert_eq!(draft.connection.username, "post@beispiel.example");
    }

    #[test]
    fn imap_accounts_keep_smtp_and_take_993() {
        let draft = form(MailProtocol::Imap)
            .to_draft(AuthMethod::Password)
            .expect("draft");
        assert_eq!(draft.connection.port, 993);
        assert_eq!(
            draft.connection.smtp_host.as_deref(),
            Some("smtp.beispiel.example")
        );
        assert_eq!(draft.connection.smtp_port, Some(465));
    }

    #[test]
    fn a_broken_smtp_port_is_reported_not_swallowed() {
        let mut input = form(MailProtocol::Imap);
        input.smtp_port = "fünf".into();
        assert!(input.to_draft(AuthMethod::Password).is_err());
    }

    #[test]
    fn quoted_lines_form_groups_even_across_empty_lines() {
        let text = "Danke.\n\nAm Montag schrieb A:\n> erste\n>\n> zweite\n\n> dritte\nGruss";
        let groups = line_groups(text);
        let kinds: Vec<bool> = groups.iter().map(|(quote, _)| *quote).collect();
        assert_eq!(kinds, [false, true, false]);
        assert_eq!(groups[1].1, ["> erste", ">", "> zweite", "", "> dritte"]);
        assert_eq!(groups[2].1, ["Gruss"]);
    }

    #[test]
    fn addresses_in_text_become_links_without_punctuation() {
        let sections =
            find_links("Siehe https://beispiel.example/a?b=1. Oder mailto:x@y.example, danke");
        let links: Vec<&str> = sections
            .iter()
            .filter_map(|section| section.link.as_deref())
            .collect();
        assert_eq!(
            links,
            ["https://beispiel.example/a?b=1", "mailto:x@y.example"]
        );
        let whole: String = sections
            .iter()
            .map(|section| section.text.as_str())
            .collect();
        assert_eq!(
            whole,
            "Siehe https://beispiel.example/a?b=1. Oder mailto:x@y.example, danke"
        );
    }

    #[test]
    fn saving_overwrites_nothing() {
        let folder = std::env::temp_dir().join(format!("rustymail-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a.pdf"));
        std::fs::write(folder.join("a.pdf"), b"x").expect("write");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a (2).pdf"));
        std::fs::write(folder.join("a (2).pdf"), b"x").expect("write");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a (3).pdf"));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    #[ignore = "creates a real account — by hand only"]
    fn create_demo_account_against_greenmail() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("core");

        runtime.block_on(async {
            // Existing ones go first, otherwise new ones pile up with every run.
            for account in core.accounts().await.expect("read") {
                core.remove_account(account.id).await.expect("remove");
            }

            // Every bee has its own GreenMail user; if none is given, the
            // shared `test`.
            let username =
                std::env::var("RUSTYMAIL_DEMO_BENUTZER").unwrap_or_else(|_| "test".to_owned());
            let id = core
                .create_account(NewAccount {
                    label: "GreenMail (lokal)".into(),
                    sender_name: Some("Test Benutzer".into()),
                    address: format!("{username}@localhost"),
                    protocol: MailProtocol::Imap,
                    connection: ConnectionSettings {
                        host: "localhost".into(),
                        port: 3993,
                        username: username.clone(),
                        tls_mode: TlsMode::Tls,
                        auth_method: mail_core::AuthMethod::Password,
                        provider: None,
                        jmap_session: None,
                        smtp_host: Some("localhost".into()),
                        smtp_port: Some(3465),
                    },
                    secret: "geheim".into(),
                })
                .await
                .expect("create");

            println!("account {id} created");
        });
    }

    /// Walks the UI's chain against the REAL data directory: accounts →
    /// folders → sync → conversations → open a conversation.
    ///
    /// A window cannot be clicked reliably from here (the pointer counts in
    /// a different coordinate space than the compositor). This test replaces
    /// the click, not the eyes: it checks whether the core gives the same
    /// answers with THIS database as in the test directory.
    #[test]
    #[ignore = "needs the container and a created demo account"]
    fn the_ui_chain_against_the_real_directory() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("core");

        runtime.block_on(async {
            let accounts = core.accounts().await.expect("accounts");
            assert_eq!(accounts.len(), 1, "run `create_demo_account…` first");

            let folder = core.folders(accounts[0].id.clone()).await.expect("folders");
            let inbox = folder
                .iter()
                .find(|o| o.role == FolderRole::Inbox)
                .expect("inbox");
            println!("folder id: {}", inbox.id);

            core.sync(inbox.id.clone()).await.expect("sync");

            let page = core
                .threads(inbox.id.clone(), None, 100)
                .await
                .expect("conversations");
            println!("conversations: {}", page.rows.len());
            for row in &page.rows {
                println!("  thread_id={:?} subject={:?}", row.thread_id, row.subject);
            }

            let strand = page.rows.first().expect("at least one conversation");
            let messages = core
                .thread(inbox.id.clone(), strand.thread_id.clone())
                .await
                .expect("conversation");
            println!("messages in the first conversation: {}", messages.len());

            assert!(
                !messages.is_empty(),
                "conversation {:?} in folder {:?} returns nothing",
                strand.thread_id,
                inbox.id
            );
        });
    }

    /// Checks the operating system's REAL keyring, not an imitation.
    ///
    /// `#[ignore]`, because it needs a running keyring service — a build
    /// server without a session has none, and a test that is red there gets
    /// switched off at some point instead of read. By hand:
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "needs a running keyring service"]
    fn the_real_keyring_writes_reads_and_deletes() {
        let keyring_store = SystemKeyring;
        let id = "probe:rustymail:test".to_owned();

        // Clean beforehand, even if a previous run was aborted.
        keyring_store.delete(id.clone()).expect("clean up before");
        assert_eq!(keyring_store.read(id.clone()).expect("read"), None);

        keyring_store
            .write(id.clone(), "geheim".to_owned())
            .expect("write");
        assert_eq!(
            keyring_store.read(id.clone()).expect("read"),
            Some("geheim".to_owned())
        );

        keyring_store.delete(id.clone()).expect("delete");
        assert_eq!(
            keyring_store.read(id).expect("read"),
            None,
            "the entry is still there after deleting"
        );
    }
}
