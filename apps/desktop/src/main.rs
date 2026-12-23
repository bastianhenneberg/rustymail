//! Die Desktop-Oberfläche: Linux, macOS und Windows aus einem Binary.
//!
//! Gezeichnet mit GPUI und den Komponenten aus gpui-kit, ohne WebView. Das
//! betrifft auch den Mailtext: Was an HTML in einer Nachricht steckt, hat der
//! Kern zu einem flachen Dokumentmodell zerlegt, und diese App zeichnet es
//! mit eigenen Mitteln. Ein Browser im Fenster kommt hier nicht hinein, und
//! zwar nicht nur aus Geschmack: Er brächte eine Skript-Laufzeit und einen
//! eigenen Netzzugang in die Anzeige fremder Post.
//!
//! Die Oberfläche hält keinen Zustand, den der Kern nicht kennt. Sie fragt,
//! stellt dar, und schickt Befehle — nichts, was sie hier entscheidet, darf
//! auf iOS oder Android anders entschieden werden.

/// Das Kürzel zum Binden: `ctrl-…` unter Linux und Windows, `cmd-…` auf dem
/// Mac. Nicht `secondary-…`: Das löst `KeyBinding::new` in gpui 0.3 nicht
/// auf, sondern bricht beim Start ab (gemessen am 18.12.2026 auf macOS).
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

/// Dasselbe Kürzel, wie es im Hinweis steht: „Strg+B“ unter Linux und
/// Windows, „⌘B“ auf dem Mac.
#[cfg(not(target_os = "macos"))]
macro_rules! shortcut {
    (shift $t:literal) => {
        concat!("Strg+Umschalt+", $t)
    };
    ($t:literal) => {
        concat!("Strg+", $t)
    };
}
#[cfg(target_os = "macos")]
macro_rules! shortcut {
    (shift $t:literal) => {
        concat!("⇧⌘", $t)
    };
    ($t:literal) => {
        concat!("⌘", $t)
    };
}

mod account_password;
mod account_setup;
mod assistant;
mod assistant_settings;
mod browser_login;
mod color_scheme;
mod context_menu;
mod drafts;
mod drag;
mod editor;
mod folder_tree;
mod keyring_store;
mod legacy_cleanup;
mod link;
mod list_options;
mod mail_font;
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
mod text_selection;
mod timeline;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::SelectEvent;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, Theme, ThemeMode, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use color_scheme::ColorScheme;
use mail_core::document::{Block, MailDocument, TextSection};
use mail_core::{
    AccountChange, AccountInfo, AccountSettings, Address, AttachmentInfo, AuthMethod, ComposeKind,
    ComposeTemplate, ConnectionSettings, Core, CoreConfig, DraftContent, DraftFile, Event,
    EventListener, FolderInfo, FolderRole, Health, Keyring, MailProtocol, MessageInfo, NewAccount,
    Provider, SearchHit, SearchResult, TextPiece, ThreadSummary, TlsMode,
};

const SERVICE: &str = "rustymail";

/// Höhe der Kopfleisten über Liste und Lesebereich. Gleich hoch, damit
/// ihre Unterkanten eine Linie bilden.
const HEADER_HEIGHT: f32 = 52.0;

/// Höhe einer Zeile der Gesprächsliste; alle sind gleich hoch.
const LINE_HEIGHT: f32 = 60.0;
/// Platz unter einer waagerecht rollenden Mail für ihre Rollleiste, damit
/// die Leiste nicht über der letzten Zeile liegt.
const SCROLLBAR: f32 = 12.0;

/// Wie viele der neuesten Mails eines Ordners nach dem Abgleich schon ihren
/// Text bekommen. Genug für das, was man nach dem Öffnen eines Ordners
/// anklickt; nicht so viel, dass ein grosser Ordner minutenlang lädt.
const PRELOAD: u32 = 25;

/// So viele Treffer zeigt die Suche. Wer mehr braucht, tippt ein Wort mehr.
const SEARCH_HITS: u32 = 100;

/// So viele Nachrichten trägt ein Durchgang des Suchindex-Nachbaus ein.
/// Klein genug, dass die Datenbank zwischendurch frei ist; jeder Durchgang
/// ist für sich festgeschrieben.
const REBUILD_STACK: u32 = 200;

actions!(rustymail, [OpenSearch, Undo]);

/// Größe des Absenderbilds im Lesebereich.
const AVATAR: f32 = 36.0;
/// Mitte des Kreises einer zugeklappten Nachricht (Abstand oben + halber
/// Kreis): Dort trifft die Linie des Verlaufs auf den Kreis.
const CARD_CLOSED_MIDDLE: f32 = 12.0 + AVATAR / 2.0;
/// Dasselbe für eine offene Nachricht.
const CARD_OPEN_MIDDLE: f32 = 16.0 + AVATAR / 2.0;

// Symbole, die gpui-kit nicht von sich aus mitbringt. Ausgewählt, nicht
// der ganze Katalog: Jedes Symbol landet im Binary.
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
        Sparkles
    ]
);

/// Erst die eigenen Symbole, dann alles, was gpui-kit selbst braucht.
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

/// Ein Symbol aus dem Lucide-Satz.
type Symbol = gpui_kit::assets::IconName;

fn main() -> std::process::ExitCode {
    // Wie `fmt::init()`, aber mit dem festen Filter des Kerns: Die Kisten,
    // die mit dem Server sprechen, melden höchstens `debug`, auch bei
    // RUST_LOG=trace. Auf `trace` stünde dort die Anmeldung mit Passwort.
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

    // Der Kern ist tokio-Code: async-imap, reqwest und die Zeitgeber
    // erwarten eine tokio-Laufzeit. GPUI hat einen eigenen Ausführer und
    // kennt tokio nicht. Also läuft der Kern auf einer eigenen Laufzeit im
    // Hintergrund, und die Oberfläche wartet nur auf das Ergebnis — ein
    // `JoinHandle` lässt sich in jedem Ausführer abwarten.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("rustymail-kern")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Keine tokio-Laufzeit: {error}");
            std::process::exit(1);
        }
    };
    // Die Unterbefehle: brauchen kein Fenster, also entscheiden sie sich vor
    // GPUI.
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
    // `Core::new` läuft im Hauptfaden; was es an tokio-Teilen anlegt, soll
    // die Laufzeit oben finden.
    let _entered = runtime.enter();

    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        // Wie die App sich in Systembenachrichtigungen nennt. Vor dem
        // ersten Fenster und der ersten Meldung (siehe GPUI).
        cx.set_app_identity("rustymail", "RustyMail");
        // „/“ nur, wo nicht getippt wird — sonst stünde in keiner Mail mehr
        // ein Schrägstrich. Esc ausserhalb eines Feldes schliesst die Suche
        // ebenso wie im Suchfeld (dort reicht das Feld es nach oben durch).
        cx.bind_keys(mailbox_keys());
        cx.bind_keys(drafts::compose_keys());
        editor::bind_keys(cx);
        #[cfg(target_os = "macos")]
        mac_menu(cx);
        // Vor dem ersten Fenster: Die Wahl gilt ab dem ersten Bild, nicht
        // erst nach einem Aufblitzen in der falschen Farbe. „Wie das
        // System“ fragt hier die Plattform; sobald das Fenster steht,
        // übernimmt dessen eigenes Erscheinungsbild (`Mailbox::new`).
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
            // Die Fensterkennung muss zum Starter-Eintrag passen
            // (`StartupWMClass=rustymail`). Ohne sie ordnet der
            // Compositor das Fenster keinem Programm zu: kein Symbol in
            // der Leiste, und ein zweiter Start öffnet scheinbar etwas
            // Fremdes.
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

/// Hell, Dunkel oder wie das System — die Wahl in den Einstellungen.
///
/// Sie ist Sache des Geräts, nicht des Kontos, und Sache der Oberfläche,
/// nicht des Kerns: iOS und Android haben dafür ihre eigenen Wege. Deshalb
/// steht sie nicht in der Datenbank, sondern als ein Wort in einer Datei
/// neben ihr ([`ColorMode::file`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ColorMode {
    Light,
    Dark,
    /// Folgt dem Erscheinungsbild des Systems, auch wenn es sich ändert.
    /// Vorgabe: Wer nichts gewählt hat, bekommt, was sein System zeigt.
    #[default]
    System,
}

impl ColorMode {
    const ALL: [(ColorMode, &'static str); 3] = [
        (ColorMode::Light, "Hell"),
        (ColorMode::Dark, "Dunkel"),
        (ColorMode::System, "Wie das System"),
    ];

    fn word(self) -> &'static str {
        match self {
            ColorMode::Light => "hell",
            ColorMode::Dark => "dunkel",
            ColorMode::System => "system",
        }
    }

    /// Unbekanntes oder Kaputtes ist „Wie das System“ — eine Datei, die
    /// jemand von Hand bearbeitet hat, soll die App nicht aufhalten.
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

    /// Keine Datei (erster Start) heisst: „Wie das System“.
    fn read_from(target: &Path) -> Self {
        std::fs::read_to_string(target)
            .map(|content| Self::from_word(&content))
            .unwrap_or_default()
    }

    /// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt
    /// die alte Wahl stehen statt einer halben.
    fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("neu");
        std::fs::write(&temporary, format!("{}\n", self.word()))?;
        std::fs::rename(temporary, target)
    }

    /// Hell oder dunkel, für dieses Erscheinungsbild des Systems.
    fn resolved(self, system: WindowAppearance) -> ThemeMode {
        match self {
            ColorMode::Light => ThemeMode::Light,
            ColorMode::Dark => ThemeMode::Dark,
            ColorMode::System => system.into(),
        }
    }
}

/// Das Farbschema „Standard“: die Farben eines Mail-Programms statt der
/// Vorgabe von gpui-kit. Angewandt von [`ColorScheme::apply`].
///
/// Die Vorgabe ist fast schwarz mit weißen Hauptknöpfen — gebaut für
/// Werkzeuge, nicht für ein Fenster, in dem man stundenlang liest. Hier:
/// drei Grautöne, die die Spalten voneinander abheben, und EIN Blau für
/// alles, was handelt oder gewählt ist. Nichts sonst ist farbig.
///
/// Dunkel: Seitenleiste am dunkelsten, Lesebereich am hellsten. Hell
/// spiegelt das: Seitenleiste am deutlichsten getönt, Lesebereich weiss —
/// dort, wo gelesen wird, steht der grösste Abstand zur Schrift. Das Blau
/// ist im Hellen eine Stufe tiefer (#2563eb statt #3b82f6): Weiss auf dem
/// helleren Blau erreicht nur 3,7:1, auf dem tieferen 5,2:1.
fn set_colors(mode: ThemeMode, cx: &mut App) {
    let color = |rgb: u32| -> Hsla { gpui_kit::rgb(rgb).into() };
    // Über `update`, nicht `global_mut`: Nur so zieht gpui-kit die
    // Farbmarken nach, aus denen die Knöpfe gezeichnet werden.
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
            // „Konto entfernen“: Die Vorgabe (Rot-600 auf Rosa) liegt unter
            // 4,5:1. Eine Stufe tiefer liest es sich, ohne lauter zu werden.
            theme.button_danger_foreground = color(0xb91c1c);
        }),
    }
}

/// Unter Linux eine Schrift wählen, die echte Fett-Schnitte mitbringt.
///
/// GPUI wertet unter Linux die Stärke-Achse variabler Schriften nicht aus
/// (gpui 0.3, gemessen am 13.12.2026). Adwaita Sans, die Vorgabe unter GNOME
/// und Omarchy, ist eine solche Schrift: Alle Stärken stecken in einer
/// Datei, und GPUI zeichnet daraus nur die normale. Fett im Mailtext und
/// ungelesene Zeilen sähen dann aus wie alles andere — und „ungelesen" ist
/// eine Information, keine Verzierung.
///
/// Auf macOS und Windows zeichnet das System die Schrift selbst; dort
/// besteht das Problem nicht, und die Systemschrift bleibt.
#[cfg(target_os = "linux")]
fn choose_font_with_bold_face(cx: &mut App) {
    const WITH_BOLD_FACE: [&str; 3] = ["Noto Sans", "Liberation Sans", "DejaVu Sans"];

    let present = cx.text_system().all_font_names();
    match WITH_BOLD_FACE
        .iter()
        .find(|family| present.iter().any(|name| name == *family))
    {
        Some(family) => {
            tracing::info!(%family, "Oberflächenschrift mit Fett-Schnitt");
            Theme::global_mut(cx).font_family = (*family).into();
        }
        None => tracing::warn!(
            "keine Schrift mit eigenem Fett-Schnitt gefunden — Fettdruck kann fehlen"
        ),
    }
}

/// Die Tasten des Postfachs. Als Liste ohne `App`, damit ein Test jede
/// Bindung einmal erzeugt (siehe `editor::keys`).
fn mailbox_keys() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(ctrl!("f"), OpenSearch, Some("Mailbox")),
        KeyBinding::new("/", OpenSearch, Some("Mailbox && !Input && !ComposeField")),
        KeyBinding::new("escape", Escape, Some("Mailbox && !Input && !ComposeField")),
        // In einem Eingabefeld nimmt Strg+Z den Text zurück, sonst den
        // letzten Umzug.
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

/// Auf dem Mac gehört zu jeder App ein Menü in der Leiste oben und ⌘Q zum
/// Beenden. Schliesst man dort das letzte Fenster, läuft eine App sonst
/// weiter, ohne dass etwas von ihr zu sehen ist — hier gibt es nur das eine
/// Fenster, also endet sie mit ihm. Unter Linux und Windows endet GPUI von
/// selbst mit dem letzten Fenster.
#[cfg(target_os = "macos")]
fn mac_menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.set_menus([Menu {
        name: "RustyMail".into(),
        items: vec![MenuItem::action("RustyMail beenden", Quit)],
        disabled: false,
    }]);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

/// Zugangsdaten auf dem Desktop: Apple Keychain, Windows Credential Manager,
/// oder der Secret Service über D-Bus. Welcher es ist, entscheidet `keyring`
/// anhand des Betriebssystems. Auf Windows gilt die Umsetzung in `keyring_store.rs`:
/// Dort passt ein langes Token nicht in einen Eintrag (Bug #1841).
struct SystemKeyring;

#[cfg(not(windows))]
impl Keyring for SystemKeyring {
    fn read(&self, id: String) -> mail_core::Result<Option<String>> {
        match entry(&id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            // „Nicht da" ist kein Fehler: Beim ersten Start ist nichts da.
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(mail_core::CoreError::Store {
                reason: format!("Tresor nicht lesbar: {error}"),
            }),
        }
    }

    fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
        entry(&id)?
            .set_password(&secret)
            .map_err(|error| mail_core::CoreError::Store {
                reason: format!("Tresor nicht beschreibbar: {error}"),
            })
    }

    fn delete(&self, id: String) -> mail_core::Result<()> {
        match entry(&id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(mail_core::CoreError::Store {
                reason: format!("Tresoreintrag nicht löschbar: {error}"),
            }),
        }
    }
}

#[cfg(not(windows))]
fn entry(id: &str) -> mail_core::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).map_err(|error| mail_core::CoreError::Store {
        reason: format!("kein Tresor erreichbar: {error}"),
    })
}

/// Ereignisse aus dem Kern. Der Rückruf kommt aus einem fremden Thread, und
/// GPUI will Änderungen am Zustand im eigenen Faden — also ein Kanal, den
/// eine Aufgabe der Oberfläche ausliest (`Mailbox::core_reports`), statt
/// eines Zugriffs auf den Zustand von aussen.
struct ChannelListener(tokio::sync::mpsc::UnboundedSender<Event>);

impl EventListener for ChannelListener {
    fn on_event(&self, event: Event) {
        tracing::debug!(?event, "Kern meldet");
        // Ist das Fenster zu, hört niemand mehr zu — kein Fehler.
        let _ = self.0.send(event);
    }
}

/// Die Eingabefelder eines Kontos — zum Anlegen wie zum Bearbeiten. Jedes
/// ist ein eigener Zustand in GPUI (Schreibmarke, Auswahl, Rückgängig);
/// gelesen wird erst beim Speichern.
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
    /// Mehrzeilig, deshalb ein anderer Feldtyp als die übrigen.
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
            // Nicht nur Kosmetik: ein Passwort, das im Klartext im Fenster
            // steht, landet in jedem Screenshot und auf jedem Bildschirm,
            // über den jemand hinwegsieht.
            password: field("", true),
            smtp_host: field("", false),
            smtp_port: field("", false),
            jmap_session: field("", false),
            signature: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder("Viele Grüße\nVorname Nachname")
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

    /// Leer für ein neues Konto. Auch das Passwort: Es aus der Oberfläche zu
    /// nehmen, sobald es im Tresor liegt, heisst, es nicht ohne Grund für die
    /// Laufzeit des Fensters im Speicher zu halten.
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

    /// Mit dem gespeicherten Stand eines Kontos füllen. Das Passwort bleibt
    /// leer — der Kern gibt es nicht heraus, und leer heisst beim Speichern:
    /// unverändert.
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

/// Was im Formular steht, als Text. Getrennt von den Feldern, damit die
/// Prüfung ohne Fenster auskommt.
struct Form {
    protocol: MailProtocol,
    /// Beim Lesen über IMAP; JMAP ist immer HTTPS.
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
    /// Der Port, wenn das Feld leer ist: 993 für IMAP, 443 für JMAP.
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
                .map_err(|_| format!("„{}“ ist kein Port", self.port.trim()))?
        };
        let smtp_port: Option<u16> = match self.smtp_port.trim() {
            "" => None,
            text => Some(
                text.parse()
                    .map_err(|_| format!("„{text}“ ist kein SMTP-Port"))?,
            ),
        };

        if self.address.trim().is_empty() {
            return Err("Ohne Adresse geht es nicht.".to_owned());
        }
        if self.host.trim().is_empty() {
            return Err("Ohne Server geht es nicht.".to_owned());
        }
        let without_empty = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
        let jmap = self.protocol == MailProtocol::Jmap;

        Ok(NewAccount {
            label: self.label.trim().to_owned(),
            sender_name: without_empty(&self.sender_name),
            address: self.address.trim().to_owned(),
            protocol: self.protocol,
            connection: ConnectionSettings {
                // Im Formular Passwort, ausser das Konto hatte schon XOAUTH2:
                // Ein Bearbeiten soll die Anmeldung nicht still umstellen.
                auth_method,
                // Setzt `settings_draft`, wenn das Konto einen hat.
                provider: None,
                host: self.host.trim().to_owned(),
                // Der Benutzername ist meistens die Adresse — aber nicht
                // immer, deshalb ein eigenes Feld mit Vorbelegung.
                username: without_empty(&self.username)
                    .unwrap_or_else(|| self.address.trim().to_owned()),
                port,
                tls_mode: if jmap { TlsMode::Tls } else { self.tls_mode },
                // JMAP sendet über HTTP, IMAP-Konten über SMTP — das jeweils
                // andere Feld wird nicht mitgespeichert.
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

/// Die Einstellungsansicht. `account_id: None` heisst: neues Konto.
struct Settings {
    account_id: Option<String>,
    protocol: MailProtocol,
    /// TLS oder STARTTLS beim Lesen (IMAP).
    tls_mode: TlsMode,
    auth_method: AuthMethod,
    /// Gesetzt bei einem Konto, das sich im Browser anmeldet. Server und
    /// Passwort zeigt das Formular dann nicht.
    provider: Option<Provider>,
    browser: Option<browser_login::BrowserRun>,
    browser_hint: Option<String>,
    /// Lädt gerade die gespeicherten Werte — dann ist das Formular noch
    /// nicht das des Kontos und darf nicht gespeichert werden.
    loading: bool,
    running: bool,
    check_running: bool,
    check: Option<Health>,
    /// Der erste Klick auf „Entfernen" fragt nur nach.
    remove_question: bool,
    hint: Option<String>,
    /// Welche Seite der Einstellungen offen ist (#11742).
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
}

/// Was nach dem Senden neu gelesen wird: Liste und offenes Gespräch.
type Reloaded = Result<(Option<list_options::List>, Option<Vec<MessageInfo>>), String>;

/// Die offene Schreibmaske: Antwort, Weiterleitung oder neue Mail.
///
/// Es gibt höchstens eine. Eine zweite Maske neben der ersten wäre ein
/// eigenes Fenster — das kommt, wenn jemand es braucht, nicht vorher.
struct ComposeForm {
    account_id: String,
    kind: ComposeKind,
    reference: Option<String>,
    to: Entity<InputState>,
    cc: Entity<InputState>,
    bcc: Entity<InputState>,
    subject: Entity<InputState>,
    /// Der Text: formatiert oder „Nur Text" (#11452).
    text: Entity<editor::ComposeField>,
    /// Was mitgeht. Nur zur Anzeige — die Dateien selbst liegen beim Entwurf
    /// im Kern, sobald es ihn gibt. Gelesen werden sie beim Anhängen und
    /// nicht beim Senden: Wer die Datei danach verschiebt, schickt trotzdem
    /// die, die er gesehen hat.
    attachments: Vec<AttachmentInfo>,
    draft: drafts::DraftState,
    /// Cc and Bcc only on request, each on its own, like Thunderbird and
    /// Spark. Open from the start when they hold someone (reply all with
    /// copies, a draft): otherwise a recipient would be hidden.
    show_cc: bool,
    show_bcc: bool,
    running: bool,
    /// Das Konto hat eine HTML-Signatur: Die Maske zeigt sie unter dem Text.
    html_signature: bool,
    /// Sie geht mit dieser Mail mit (`DraftContent::with_signature`).
    with_signature: bool,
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
        // Formatiert: das Original als Dokument, eine Zitatebene tiefer.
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
        // Wer antwortet, schreibt sofort. Wer weiterleitet oder neu
        // schreibt, muss erst sagen, an wen.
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

    /// Einen Entwurf weiterschreiben. Steht schon ein Empfänger da, geht es
    /// im Text weiter.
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
        let to = field(content.to, "Empfänger, durch Komma getrennt", window, cx);
        let cc = field(content.cc, "", window, cx);
        let bcc = field(content.bcc, "sieht sonst niemand", window, cx);
        let subject = field(content.subject, "", window, cx);
        // Die Schreibmarke steht am Anfang — über Signatur und Zitat, wo man
        // zu schreiben anfängt. Ohne Dokument ist es ein Entwurf in „Nur
        // Text“ (oder von vor #11452).
        let plain_text = content.document.is_none();
        let document = content
            .document
            .unwrap_or_else(|| mail_core::ComposeDocument::from_plain_text(&content.text));
        let text = cx.new(|cx| editor::ComposeField::new(document, images, plain_text, window, cx));
        // The signature stands where it goes out: between the own text and
        // the quote (#11800). A reply opens with the quote folded, as in
        // Gmail; a forward shows what it forwards.
        let mailbox = cx.entity();
        let room = cx.new(|cx| signature::SignaturePlace::new(mailbox, cx));
        let fold = matches!(kind, ComposeKind::Reply | ComposeKind::ReplyAll);
        text.update(cx, |field, cx| {
            field.set_boundary_slot(Some(room.into()), cx);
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
            // Steht fest, sobald die Signatur des Kontos gelesen ist
            // (`load_signature`); ein Entwurf mit Signatur zeigt sie sofort.
            html_signature: with_signature,
            with_signature,
        };
        compose_form.watch(window, cx);
        compose_form
    }
}

/// Liest die gewählten Dateien. Was zu groß ist, wird gar nicht erst
/// gelesen — eine 4-GB-Datei soll nicht im Speicher landen, nur um dann
/// abgelehnt zu werden.
fn read_files(paths: &[PathBuf]) -> (Vec<DraftFile>, Vec<String>) {
    let mut files = Vec::new();
    let mut error = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Anhang".to_owned());
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > mail_core::MAX_ATTACHMENTS {
            error.push(format!(
                "„{name}“ ist {} groß — mehr als {} MB nimmt der Versand nicht an.",
                size_readable(size),
                mail_core::MAX_ATTACHMENTS / (1024 * 1024)
            ));
            continue;
        }
        match std::fs::read(path) {
            Ok(content) => files.push(DraftFile {
                file_name: name,
                // Den Typ rät der Kern aus der Endung — eine Stelle für alle
                // drei Oberflächen.
                media_type: None,
                content,
            }),
            Err(reason) => error.push(format!("„{name}“ ließ sich nicht lesen: {reason}")),
        }
    }
    (files, error)
}

/// Adressen so, wie man sie in ein Feld tippen würde.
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
            // Ein Komma im Namen bräche das Feld an der falschen Stelle auf.
            if name.contains(',') {
                format!("\"{name}\" <{}>", address.address)
            } else {
                format!("{name} <{}>", address.address)
            }
        }
        _ => address.address.clone(),
    }
}

/// Die Zeile über dem Zitat samt Zitat, für „Nur Text“.
fn introduce_quote(kind: ComposeKind, quote: &mail_core::Quote) -> String {
    format!("{}\n{}", quote_header(kind, quote), quote.text)
}

/// Die Zeile über dem Zitat. Das Datum formatiert die Oberfläche, nicht der
/// Kern — siehe `mail_core::Zitat`.
fn quote_header(kind: ComposeKind, quote: &mail_core::Quote) -> String {
    use chrono::{Local, TimeZone};
    let date = Local
        .timestamp_millis_opt(quote.sent_at)
        .single()
        .map(|time| time.format("%d.%m.%Y um %H:%M").to_string())
        .unwrap_or_default();
    match kind {
        ComposeKind::Forward => {
            let mut header = format!(
                "---------- Weitergeleitete Nachricht ----------\nVon: {}\nDatum: {date}\nBetreff: {}\nAn: {}\n",
                address_readable(&quote.from),
                quote.subject,
                address_field(&quote.to),
            );
            if !quote.cc.is_empty() {
                header.push_str(&format!("Kopie: {}\n", address_field(&quote.cc)));
            }
            header
        }
        _ => format!("Am {date} schrieb {}:", address_readable(&quote.from)),
    }
}

/// Die Originalansicht einer Nachricht: angefordert, gezeichnet, verortet.
struct Original {
    /// Wofür zuletzt angefordert: Breite, Skalierung, Zahl der Bilder,
    /// dunkle Oberfläche. Ändert sich eins davon, wird neu gezeichnet.
    requested: (f32, f32, usize, bool),
    /// Wann zum ersten Mal angefordert — für die Messung „bis sichtbar“.
    since: Instant,
    drawn: Option<Drawn>,
    /// Wo die Darstellung zuletzt auf dem Schirm stand. Ein Klick kommt in
    /// Fensterkoordinaten; der Treffertest braucht sie relativ zur Mail.
    surface: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// Was schon einmal geholt werden sollte. Ein Bild, das nicht kommt
    /// (404, kaputt), fehlt nach jedem Neuzeichnen wieder — ohne diese
    /// Liste würde es dann jedes Mal neu angefragt, und bei einem
    /// Zählpixel hiesse das: jedes Mal eine neue Lesebestätigung.
    tried: HashSet<String>,
    /// Was zuletzt unter dem Mauszeiger lag (Zeigerform, Linkziel).
    pointer: mail_html::HitTarget,
    /// Waagerechte Rolle, wenn die Mail breiter ist als die Spalte (#11530).
    role: ScrollHandle,
}

impl Original {
    /// Ist die Zeichnung breiter als die Spalte, für die sie bestellt wurde?
    /// Dann rollt die Mail waagerecht.
    fn too_wide(&self) -> bool {
        let column = self.requested.0;
        column >= 1.0
            && self
                .drawn
                .as_ref()
                .is_some_and(|drawn| drawn.width > column + 0.5)
    }

    /// Um so viel ist die Mail waagerecht gerollt (Punkte, ≥ 0).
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
    /// Logische Breite der Zeichnung: die Spalte, oder mehr, wenn die Mail
    /// breiter ist.
    width: f32,
    /// Oberkante, Breite, Höhe (logisch) und das Bild jeder Kachel.
    tiles: Vec<(f32, f32, f32, Arc<RenderImage>)>,
    /// Was das HTML laden wollte und nicht bekam.
    missing_sources: Vec<String>,
    /// Farbe unten links im letzten Streifen, als `0xRRGGBB`: der Grund, auf
    /// dem die Mail endet. Mit ihm wird die Fläche darunter gefüllt.
    reason: Option<u32>,
}

struct Mailbox {
    runtime: tokio::runtime::Handle,
    core: Option<Arc<Core>>,
    /// Zählt die begonnenen Browser-Anmeldungen (`BrowserRun::index`).
    browser_runs: u64,
    accounts: Vec<AccountInfo>,
    selected_account: Option<String>,
    /// Die Ordner des gewählten Kontos; die der übrigen: `other_accounts`.
    folder: Vec<FolderInfo>,
    other_accounts: sidebar_collapse::OtherAccounts,
    /// Welche Konten der Seitenleiste offen sind (`sidebar_collapse.rs`).
    sidebar_collapse: sidebar_collapse::CollapseState,
    selected_folder: Option<String>,
    threads: Vec<ThreadSummary>,
    selected_thread: Option<String>,
    messages: Vec<MessageInfo>,
    thread_loading: bool,
    compose: Option<ComposeForm>,
    /// Welche Nachrichten des offenen Gesprächs ausgeklappt sind. Ältere
    /// stehen zugeklappt als eine Zeile da — ein Verlauf mit zwölf Mails
    /// soll nicht zwölf Bildschirme lang sein.
    expanded: HashSet<String>,
    /// Nachrichten, deren Zitate eingeblendet sind.
    quotes_open: HashSet<String>,
    /// Nachrichten, deren zitierter Verlauf gezeigt wird. Ausgeblendet ist
    /// er nur, wo der Kern ihn im Gespräch belegt hat (`thread_with.rs`).
    history_open: HashSet<String>,
    /// Nachrichten, deren wiederholte Signatur ganz gezeigt wird.
    signature_open: HashSet<String>,
    /// Ältere gelesene Nachrichten stehen gebündelt als „N ältere“, bis
    /// jemand das Bündel öffnet.
    bundle_open: bool,
    /// Which way the conversation runs, oldest or newest on top (#11775).
    time_order: timeline::TimeOrder,
    /// Bildlauf der Leseansicht: beim Öffnen dorthin, wo man weiterliest
    /// (`history::scroll_target_for`).
    timeline_scroll: ScrollHandle,
    /// Wohin die Leseansicht rollt (Kind der Spalte), bis jemand selbst
    /// rollt oder klickt. Es wird bei jedem Zeichnen neu angefordert: Die
    /// Originale wachsen erst, wenn Blitz sie gezeichnet hat, und vorher
    /// liesse sich nicht weit genug rollen.
    scroll_target: Option<usize>,
    /// „Gesendet“ wartet auf das Ende des ersten Eingangs-Abgleichs. Beide
    /// teilen sich eine IMAP-Verbindung; käme „Gesendet“ zuerst dran, wäre
    /// der Eingang doppelt so spät da (gemessen in
    /// `mail-core/tests/sent_against_greenmail.rs`).
    sent_due: bool,
    /// Die gefalteten Fassungen als Dokument für die schlichte Ansicht, je
    /// Nachricht: ohne Verlauf, ohne Verlauf und Signatur. Einmal beim
    /// Eintreffen zerlegt, nicht bei jedem Zeichnen.
    folded: HashMap<String, (Option<MailDocument>, Option<MailDocument>)>,
    /// Geladene Bilder, je Nachricht und Quelle.
    images: HashMap<(String, String), Arc<Image>>,
    /// Nachrichten, deren externe Bilder laden dürfen: angeklickt, oder
    /// der Absender ist freigegeben.
    remote_images: HashSet<String>,
    /// Absender, deren Bilder ohne Nachfrage laden (`remote_content.rs`).
    remote_content_permissions: remote_content::RemoteContentPermissions,
    /// Ein angeklickter Verweis, der auf Bestätigung wartet.
    link_question: Option<link::Prompt>,
    /// Die Originalansicht, in der gerade Text markiert ist.
    selection_original: Option<String>,
    /// Ein Mausdruck in einer Originalansicht, solange er hält.
    drag: Option<text_selection::Drag>,
    /// Das Ziel des Verweises unter dem Mauszeiger, unten eingeblendet.
    pointer_target: Option<String>,
    /// HTML-Mails in der Originalansicht (Blitz, so wie der Absender sie
    /// gemeint hat). Aus: die schlichte Ansicht aus dem flachen Dokument.
    original_view: bool,
    /// Zeichnet die Originalansicht auf einem eigenen Faden.
    painter: mail_html::Renderer,
    /// Gezeichnete Originalansichten, je Nachricht.
    originals: HashMap<String, Original>,
    loading: bool,
    fields: Fields,
    /// Der Signaturteil der Einstellungen (#11448).
    signature_form: signature::SignatureForm,
    signatures: signature::Signatures,
    /// Offen, wenn die Einstellungen gezeigt werden. Sie ersetzen dann
    /// Gesprächsliste und Lesespalte.
    settings: Option<Settings>,
    hint: Option<String>,
    /// Hell, Dunkel oder wie das System.
    color_mode: ColorMode,
    color_scheme: ColorScheme,
    /// Die Schrift für Mails ohne Schriftangabe (`mail_font.rs`).
    mail_font: mail_html::DefaultFont,
    /// Die Breiten von Ordnerleiste und Liste (`pane_widths.rs`), dazu die
    /// Fensterbreite, die `render` zuletzt gemessen hat, und ob gerade
    /// eine Trennlinie gezogen wird.
    pane_widths: pane_widths::PaneWidths,
    window_width: f32,
    drags: bool,
    /// Die Schriftauswahl der Einstellungen, angelegt beim ersten Öffnen
    /// (die Liste der Schriften braucht einen Suchlauf), samt Abo.
    font_choice: Option<(Entity<mail_font::FontChoice>, Subscription)>,
    /// Systembenachrichtigung bei neuer Post, an oder aus.
    notifications: notification::Notifications,
    /// Der Postfachassistent: Einstellungsseite und was der Kern über
    /// Quelle und Einwilligungen gesagt hat (`assistant_settings.rs`).
    assistant: assistant_settings::AssistantSettings,
    /// „Zusammenfassen“ je Gespräch, nur im Arbeitsspeicher (`assistant.rs`).
    summaries: assistant::Summaries,
    /// Neue Post, die sich gleich meldet, und gezeigte Meldungen für den
    /// Klick (`notification.rs`).
    mail_notifications: notification::MailNotifications,
    /// Die Uhr, nach der wartende Post sich meldet.
    _notify_timer: Option<Task<()>>,
    /// Hört auf das Erscheinungsbild des Fensters — wirkt nur bei
    /// „Wie das System“.
    _appearance: Subscription,
    /// Hält das gewählte Konto frisch, ohne Klick (Klingel und Takt im
    /// Kern). Wird ersetzt, wenn ein anderes Konto gewählt wird; die alte
    /// endet dabei von selbst.
    watching: Option<Arc<mail_core::Watch>>,
    /// Filter und Sortierung der Gesprächsliste (`list_options.rs`).
    list_options: list_options::ListOptions,
    /// Bildlauf der Gesprächsliste. Gemerkt, damit neue Post oben die
    /// Zeilen, die man gerade ansieht, nicht wegschiebt.
    list_scroll: UniformListScrollHandle,
    /// Kommt das Fenster wieder nach vorn, wird sofort abgeglichen statt
    /// auf den nächsten Takt zu warten.
    _window_active: Subscription,
    /// Zählt, wie oft das offene Gespräch gelesen oder eine Gelesen-Flagge
    /// gesetzt wurde. Eine Antwort des Kerns, die zu einem älteren Stand
    /// gehört, darf den neueren nicht überschreiben.
    thread_state: u64,
    /// Während das Gespräch noch lud, kam Post in seinen Ordner: danach
    /// einmal nachladen.
    thread_again: bool,
    /// Bildlauf der Trefferliste, aus demselben Grund gemerkt wie
    /// `list_scroll`.
    hits_scroll: UniformListScrollHandle,
    /// Das Suchfeld über der Gesprächsliste.
    search_field: Entity<InputState>,
    /// Gesetzt, solange etwas im Suchfeld steht: Dann zeigt die Liste
    /// Treffer statt des Ordners.
    search_result: Option<SearchResult>,
    /// Die Eingabe, nach der gerade beim Server gesucht wird — solange
    /// gesetzt, steht statt des Knopfs „Suche auf dem Server …“ da.
    server_search: Option<String>,
    /// Der Ordner, aus dem das offene Gespräch stammt. Meist der gewählte;
    /// ein Suchtreffer kann aus jedem Ordner des Kontos kommen.
    thread_folder: Option<String>,
    /// Der Fokus des Fensters selbst, damit Strg+F, „/“ und Esc auch
    /// ankommen, wenn kein Feld den Fokus hat.
    focus_handle: FocusHandle,
    _search: Subscription,
    /// Auswahl, Ziehen, Rückgängig, Schlummern (`drag.rs`).
    filing: drag::Drag,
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

        // Ohne Kern gibt es keine App — aber ein Fenster mit der Begründung
        // ist besser als ein Absturz beim Start, bei dem niemand die Meldung
        // sieht.
        let (core, hint) = match core {
            Ok(core) => {
                #[cfg(feature = "test-support")]
                browser_login::test_provider(&core);
                (Some(core), None)
            }
            Err(error) => (None, Some(error.to_string())),
        };

        let search_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(concat!(
                "Suchen  (",
                shortcut!("F"),
                " oder /)"
            ))
        });
        let search = cx.subscribe_in(&search_field, window, |this, _field, event, window, cx| {
            match event {
                InputEvent::Change => this.run_search(window, cx),
                // Enter heisst: auch beim Server. Nur dann, nicht je Taste —
                // bei IMAP ist das ein Befehl je Ordner.
                InputEvent::PressEnter { .. } => this.search_on_server(window, cx),
                _ => {}
            }
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut mailbox = Self {
            runtime,
            core,
            browser_runs: 0,
            accounts: Vec::new(),
            selected_account: None,
            folder: Vec::new(),
            other_accounts: Default::default(),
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
            bundle_open: false,
            time_order: timeline::TimeOrder::read_from(&timeline::TimeOrder::file(&data_dir())),
            timeline_scroll: ScrollHandle::new(),
            scroll_target: None,
            sent_due: false,
            folded: HashMap::new(),
            images: HashMap::new(),
            remote_images: HashSet::new(),
            remote_content_permissions: Default::default(),
            link_question: None,
            selection_original: None,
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
            mail_notifications: Default::default(),
            _notify_timer: None,
            _appearance: cx.observe_window_appearance(window, |this, window, cx| {
                // Das Fenster meldet sich auch ohne echten Wechsel (beim
                // Start mehrmals). Neu gefärbt wird nur, wenn sich etwas ändert.
                let mode = this.color_mode.resolved(window.appearance());
                if this.color_mode == ColorMode::System && cx.theme().mode != mode {
                    tracing::info!(?mode, "System wechselt die Darstellung");
                    this.color_scheme.apply(mode, cx);
                }
            }),
            watching: None,
            list_scroll: UniformListScrollHandle::new(),
            _window_active: cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    // Wer hinsieht, sieht die neue Post in der Liste.
                    this.mail_notifications.discard();
                    // Was ohne Netz nicht kam, noch einmal versuchen.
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
        };
        let itself = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            itself
                .update(cx, |this, cx| this.close_window(cx))
                .unwrap_or(true)
        });
        mailbox.listen_for_notifications(notices, window, cx);
        Self::answer_notification(window, cx);
        // Beim Start stand noch kein Fenster; dessen Erscheinungsbild ist
        // unter Linux das verlässlichere (gpui-kit #104).
        if mailbox.color_mode == ColorMode::System {
            let mode = mailbox.color_mode.resolved(window.appearance());
            mailbox.color_scheme.apply(mode, cx);
        }
        mailbox.load_accounts(window, cx);
        mailbox.rebuild_search();
        mailbox
    }

    /// Trägt im Hintergrund in den Suchindex nach, was dort fehlt — auf
    /// Geräten mit Bestand von vor dem Index einmal alles, sonst nichts.
    ///
    /// Stapelweise, jeder Stapel für sich festgeschrieben: Wird die App
    /// mittendrin beendet, macht der nächste Start beim Rest weiter. Die
    /// Oberfläche wartet nicht darauf; was noch fehlt, findet die Suche bis
    /// dahin nur über Betreff und Absender.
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
                        tracing::warn!(%error, "Suchindex: Nachbau abgebrochen");
                        return;
                    }
                }
                // Zwischen zwei Stapeln die Datenbank freigeben — Liste und
                // Lesen sollen nicht hinter dem Nachbau anstehen.
                tokio::task::yield_now().await;
            }
            if total > 0 {
                tracing::info!(
                    count = total,
                    ms = begin.elapsed().as_millis() as u64,
                    "Suchindex nachgetragen"
                );
            }
        });
    }

    /// Sucht, was im Suchfeld steht, im gewählten Konto. Bei jedem
    /// Tastendruck — die Suche im eigenen Bestand braucht Millisekunden.
    /// Antworten kommen in beliebiger Reihenfolge zurück; es zählt nur die,
    /// die zur jetzigen Eingabe passt.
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
                    // Die Antwort des Servers auf dieselbe Eingabe ist schon
                    // da: Die lokale weiss weniger.
                    let already_on_server = this.search_result.as_ref().is_some_and(|existing| {
                        !existing.local_only && existing.query == result.query
                    });
                    if !already_on_server
                        && this.search_field.read(cx).value().as_ref() == result.query.as_str()
                    {
                        // Eine andere Eingabe ist eine andere Liste: von oben.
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
                    tracing::warn!(%error, "Suche fehlgeschlagen");
                    this.hint = Some(error.to_string());
                }
            },
        );
    }

    /// „Auch auf dem Server suchen“: findet, was hier nicht liegt, und legt
    /// es ab. Die Antwort kommt über dieselbe Trefferliste; sie gilt nur,
    /// wenn im Feld noch dasselbe steht.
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
                                "Suche auf dem Server"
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
                        tracing::warn!(%error, "Suche auf dem Server fehlgeschlagen");
                        this.server_search = None;
                        this.hint = Some(format!("Suche auf dem Server: {error}"));
                    }
                }
                cx.notify();
            },
        );
    }

    /// Dieselbe Suche still noch einmal, weil sich der Bestand geändert hat.
    /// Neue Treffer kommen nach ihrem Datum dazu, verschwundene fallen raus,
    /// die übrigen bleiben, wo sie stehen — und was man gerade ansieht,
    /// rutscht nicht weg.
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
                        tracing::warn!(%error, "Suche nicht nachgezogen");
                        return;
                    }
                };
                // Inzwischen weitergetippt, Suche zu oder anderes Konto?
                if this.selected_account.as_deref() != Some(asked.as_str())
                    || this.search_field.read(cx).value().as_ref() != new.query.as_str()
                {
                    return;
                }
                let Some(old_result) = this.search_result.take() else {
                    return;
                };
                // War schon beim Server gesucht, bleibt das so: Die Funde,
                // die der eigene Index nicht trifft (Teilwort, Körper fehlt),
                // fielen sonst beim nächsten Abgleich wieder heraus.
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
                tracing::info!(count = new.hits.len(), "Suche nachgezogen");
                this.hits_without_shifting(&old_result.hits, &new.hits);
                this.search_result = Some(new);
                cx.notify();
            },
        );
    }

    /// Hält den obersten sichtbaren Treffer an seiner Stelle auf dem Schirm.
    /// Ganz oben bleibt es oben, wie in der Gesprächsliste.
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

    /// Strg+F oder „/“: ins Suchfeld, vorhandenen Text markiert.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() || self.compose.is_some() {
            return;
        }
        self.search_field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    /// Esc: Suchfeld leeren, zurück zur Liste des gewählten Ordners. Ein
    /// Gespräch aus einem anderen Ordner schliesst mit — es gehört nicht zu
    /// der Liste, die jetzt wieder dasteht.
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

    /// An oder aus, sofort und für das nächste Mal. Wie bei der Darstellung:
    /// Geht das Speichern nicht, gilt die Wahl bis zum Beenden.
    fn choose_notifications(&mut self, on: bool, cx: &mut Context<Self>) {
        self.notifications = notification::Notifications { on };
        if !on {
            self.mail_notifications.discard();
        }
        if let Err(error) = self
            .notifications
            .save_to(&notification::Notifications::file(&data_dir()))
        {
            tracing::warn!(%error, "Benachrichtigungen nicht gespeichert");
            self.hint = Some(format!(
                "Benachrichtigungen gelten bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
        cx.notify();
    }

    /// Neue Post meldet sich als Systembenachrichtigung — nur wenn das
    /// Fenster nicht vorn ist (sonst sieht man sie in der Liste) und nur,
    /// wenn es in den Einstellungen an ist. Sie wartet kurz, damit ein Schub
    /// eine Meldung wird (`notification::COLLECT`).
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

    /// Die Uhr ist abgelaufen: je Konto eine Meldung. Kam das Fenster
    /// inzwischen nach vorn, hat `discard` die Warteschlange schon geleert.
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
                "Systembenachrichtigung: neue Post"
            );
            cx.show_system_notification(SystemNotification {
                tag: id.into(),
                title: heading.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }

    /// Ein Klick auf die Benachrichtigung öffnet, worum es ging: bei einer
    /// Nachricht das Gespräch, bei mehreren den Eingang — und bittet, das
    /// Fenster nach vorn zu holen. Ob der Compositor das ohne frische
    /// Eingabe im Fenster erlaubt, entscheidet er (siehe GPUI `activate`).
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
            tracing::info!(%id, "Benachrichtigung angeklickt, aber nicht mehr bekannt");
            return;
        };
        tracing::info!(
            count = notified.messages.len(),
            "Benachrichtigung angeklickt"
        );
        if self.settings.is_some() {
            self.close_settings(cx);
        }
        if self.selected_account.as_deref() != Some(notified.account_id.as_str()) {
            // Ein anderes Konto: Wählen öffnet dessen Eingang.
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

    /// Die Wahl aus den Einstellungen: sofort anwenden, dann merken. Kann
    /// sie nicht gespeichert werden, gilt sie trotzdem bis zum Beenden —
    /// und der Hinweis sagt, dass sie danach weg ist.
    fn choose_color_mode(&mut self, mode: ColorMode, window: &mut Window, cx: &mut Context<Self>) {
        self.color_mode = mode;
        self.color_scheme
            .apply(mode.resolved(window.appearance()), cx);
        if let Err(error) = mode.save() {
            tracing::warn!(%error, "Darstellung nicht gespeichert");
            self.hint = Some(format!(
                "Darstellung gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
        cx.notify();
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
            self.hint = Some(format!(
                "Reihenfolge gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
        cx.notify();
    }

    /// Das Farbschema aus den Einstellungen (#11628), wie die Darstellung:
    /// sofort anwenden, dann merken.
    fn choose_color_scheme(
        &mut self,
        schema: ColorScheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color_scheme = schema;
        schema.apply(self.color_mode.resolved(window.appearance()), cx);
        if let Err(error) = schema.save_to(&ColorScheme::file(&data_dir())) {
            tracing::warn!(%error, "Farbschema nicht gespeichert");
            self.hint = Some(format!(
                "Farbschema gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
        cx.notify();
    }

    /// Die Schriftwahl aus den Einstellungen (#11585): sofort anwenden — die
    /// offenen Originale werden neu angefordert —, dann merken.
    fn choose_mail_font(&mut self, default: mail_html::DefaultFont, cx: &mut Context<Self>) {
        if self.mail_font == default {
            return;
        }
        self.mail_font = default;
        for original in self.originals.values_mut() {
            original.requested = Default::default();
        }
        if let Err(error) = mail_font::save_to(&self.mail_font, &mail_font::file(&data_dir())) {
            tracing::warn!(%error, "Mailschrift nicht gespeichert");
            self.hint = Some(format!(
                "Schrift gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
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

    /// Liest die Ereignisse des Kerns im Faden der Oberfläche. Kommen mehrere
    /// auf einmal (der Beobachter gleicht oft mehrere Ordner hintereinander
    /// ab), werden sie zusammen behandelt — eine Liste liest man einmal neu,
    /// nicht fünfmal.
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

    /// Hat ein Abgleich etwas verändert — gleich ob vom Beobachter oder vom
    /// eigenen Ordnerwechsel —, ziehen Zähler, Liste, das offene Gespräch
    /// und eine offene Suche nach. Ohne Änderung
    /// passiert nichts: Der Takt läuft jede Minute, und eine Liste, die jede
    /// Minute neu gesetzt wird, flackert.
    fn core_reports(&mut self, events: Vec<Event>, window: &mut Window, cx: &mut Context<Self>) {
        let mut counter: Vec<String> = Vec::new();
        let mut list = false;
        let mut thread = false;
        let mut changed_folders: Vec<String> = Vec::new();
        for event in events {
            if let Event::AccountHealth { account_id, health } = event {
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

    /// Ein Abgleich bringt nur Kopfzeilen. Passt eine neue Mail allein über
    /// ihren Text zur offenen Suche, findet sie sich erst, wenn der Text da
    /// ist — also holen und dann noch einmal suchen.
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
                        Err(error) => tracing::warn!(%error, "Vorladen fehlgeschlagen"),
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

    /// Das offene Gespräch still nachziehen. Neue Nachrichten kommen
    /// zugeklappt und ungelesen dazu; nichts wird dabei als gelesen gesetzt.
    /// Was schon dasteht, bleibt unangetastet — aufgeklappte Karten,
    /// Zitate, Bilder, Originalansicht, Bildlauf.
    fn reload_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Lädt es noch, war dessen Anfrage vielleicht schon vor der neuen
        // Post durch: danach noch einmal.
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
                // Inzwischen geschlossen, ein anderes Gespräch, eine neuere Anfrage oder
                // eine gesetzte Flagge (die fragt selbst noch einmal).
                let is_open = this
                    .thread_reference()
                    .map(|(_, folder_id, thread_id)| (folder_id, thread_id));
                if this.thread_state != state || is_open != Some(asked) {
                    return;
                }
                let fresh = match result {
                    Ok(fresh) => fresh,
                    Err(error) => {
                        tracing::warn!(%error, "Gespräch nicht nachgezogen");
                        return;
                    }
                };
                let before: HashMap<String, Option<mail_core::QuoteFold>> = this
                    .messages
                    .iter()
                    .map(|message| (message.id.clone(), message.quote_fold.clone()))
                    .collect();
                let new_items = catch_up_messages(&mut this.messages, fresh);
                // Hat sich eine Faltung geändert, zeichnet ihr Original neu.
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
                    tracing::info!(count = new_items.len(), "Gespräch nachgezogen");
                }
                this.load_inline_images(&new_items, window, cx);
                this.fetch_image_state(window, cx);
                cx.notify();
            },
        );
    }

    /// Inline-Bilder stecken in der Mail selbst und verraten niemandem
    /// etwas: Die werden gleich geholt.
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

    /// Die Gesprächsliste still aus dem Bestand neu lesen: kein „lädt…",
    /// keine geleerte Liste. Die Zeilen werden getauscht, die Liste bleibt
    /// dieselbe — Auswahl (über die Kennung) und Bildlaufstelle bleiben.
    fn reload_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder)) = (self.core.clone(), self.selected_folder.clone()) else {
            return;
        };
        // Läuft gerade ein Ordnerwechsel, liest der die Liste ohnehin.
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
                        tracing::info!(count = list.page.rows.len(), "Gesprächsliste nachgezogen");
                        this.insert_on_top_without_shifting(&list.page.rows);
                        this.adopt_list(list);
                        cx.notify();
                    }
                    Err(error) => tracing::warn!(%error, "Liste nicht nachgezogen"),
                }
            },
        );
    }

    /// Kommen oben Zeilen dazu, während weiter unten gelesen wird, rückt der
    /// Bildlauf um genau diese Zeilen nach: Was man ansah, bleibt stehen.
    /// Ganz oben bleibt es oben — dort will man die neue Post sehen.
    fn insert_on_top_without_shifting(&self, new: &[ThreadSummary]) {
        let Some(first_old) = self.threads.first() else {
            return;
        };
        let also = new
            .iter()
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

    /// Schickt Arbeit an den Kern und holt das Ergebnis in den Faden der
    /// Oberfläche zurück.
    ///
    /// Die Arbeit läuft auf der tokio-Laufzeit, das Abwarten in GPUI. Ist das
    /// Fenster inzwischen zu, verfällt das Ergebnis still — es gibt niemanden
    /// mehr, dem man es zeigen könnte.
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
                    // Eine Panik im Kern bringt nicht das Fenster um — sie
                    // wird gezeigt wie jeder andere Fehler.
                    Err(error) => {
                        tracing::error!(%error, "Kernaufgabe abgebrochen");
                        this.hint = Some(format!("Interner Fehler: {error}"));
                        this.loading = false;
                        this.thread_loading = false;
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
                    // Ohne Konto gibt es nichts anderes zu tun.
                    if none && this.settings.is_none() {
                        this.open_settings(None, window, cx);
                    }
                    this.sync_other_accounts(window, cx);
                    this.assistant_load(window, cx);
                }
                // Fehler werden gezeigt, nicht verschluckt. Eine Oberfläche,
                // die bei einem Fehlschlag leer bleibt, sieht aus wie ein
                // Postfach ohne Post.
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    fn choose_account(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_account_with(id, None, window, cx)
    }

    /// Wählt ein Konto und öffnet `target`, ohne Angabe den Eingang.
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
            // Die Ordner des alten Kontos können sichtbar bleiben; keiner
            // davon ist jetzt noch der offene.
            self.selected_folder =
                sidebar_collapse::to_open(self.folders_of(&id), target.as_deref());
            self.threads.clear();
            self.filing.selection.clear();
        }
        self.selected_account = Some(id.clone());
        let before = self.selected_folder.clone();
        let asked = id.clone();
        // Treffer aus dem vorigen Konto gehören nicht zum neuen.
        self.end_search(window, cx);
        // Sichtbar machen, DASS etwas läuft. Eine Ordnerliste über eine
        // langsame Leitung braucht Sekunden, und eine Oberfläche, die dabei
        // unverändert aussieht, wirkt kaputt.
        self.loading = true;
        self.hint = None;
        cx.notify();

        self.in_core(
            window,
            cx,
            async move { core.folders(id).await.map_err(|error| error.to_string()) },
            move |this, result, window, cx| match result {
                // Inzwischen ein anderes Konto gewählt: Die Liste gehört in
                // die Seitenleiste, öffnen darf sie nichts mehr.
                _ if this.selected_account.as_ref() != Some(&asked) => {
                    if let Ok(folder) = result {
                        this.other_accounts
                            .insert(asked, sidebar_collapse::OtherFolders::Ready(folder));
                    }
                }
                Ok(folder) => {
                    tracing::info!(count = folder.len(), "Ordnerliste da");
                    // Den Eingang gleich öffnen. Niemand startet ein
                    // Mailprogramm, um danach den Eingang anzuklicken. Hat
                    // während des Ladens jemand selbst einen Ordner geöffnet,
                    // bleibt es dabei.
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
                    tracing::warn!(%reason, "Ordnerliste fehlgeschlagen");
                    this.loading = false;
                    this.hint = Some(reason);
                }
            },
        );
    }

    /// „Gesendet“ einmal im Hintergrund abgleichen: Daraus kommen die
    /// eigenen Antworten eines Gesprächs. Danach hält ihn der Beobachter
    /// aktuell. Ein Fehler hier kostet nur die eigenen Antworten — er wird
    /// protokolliert, nicht gezeigt.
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
                    tracing::warn!(%error, "Gesendet nicht abgeglichen");
                }
            },
        );
    }

    /// Den Beobachter für das gewählte Konto starten. Der alte (anderes
    /// Konto) endet, sobald er ersetzt ist.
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
                    // Inzwischen ein anderes Konto? Dann fällt diese gleich.
                    if this.selected_account.as_deref() == Some(asked.as_str()) {
                        watching.show_folder(this.selected_folder.clone());
                        this.watching = Some(watching);
                    }
                }
                Err(error) => tracing::warn!(%error, "Beobachter nicht gestartet"),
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
        // Ein anderer Ordner beginnt oben; der Bildlauf ist jetzt gemerkt
        // und fiele sonst nicht mehr mit der geleerten Liste weg.
        self.list_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(0.0)));
        self.selected_folder = Some(id.clone());
        self.threads.clear();
        self.list_options.new_folder();
        // Wer einen Ordner anklickt, will ihn sehen, nicht die Suche.
        self.end_search(window, cx);
        self.loading = true;
        self.hint = None;
        cx.notify();

        // Zuerst, was schon da ist: Die Liste aus der Datenbank braucht eine
        // Millisekunde, der Abgleich mit dem Server eine Zehntelsekunde bis
        // Sekunden. Wer auf den Server wartet, bevor er etwas zeigt, macht
        // jeden Ordnerwechsel so langsam wie die Leitung.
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
                    // Inzwischen ein anderer Ordner oder Filter gewählt? Dann
                    // gehört diese Liste nicht mehr auf den Schirm.
                    if !this.request_is_current(&request) {
                        return;
                    }
                    if let Ok(list) = list {
                        tracing::info!(count = list.page.rows.len(), "Gesprächsliste da (Bestand)");
                        // Leer heisst hier nicht „keine Post", sondern „noch
                        // nie abgeglichen" — dann bleibt „lädt…" stehen.
                        this.loading = list.page.rows.is_empty();
                        this.adopt_list(list);
                        cx.notify();
                    }
                }
            },
        );

        // Dann abgleichen, im Hintergrund, und die Liste ein zweites Mal aus
        // der Datenbank lesen. Neue Post taucht so einfach auf.
        let sync_folder = id.clone();
        let asked = request.clone();
        self.in_core(
            window,
            cx,
            async move {
                let sync = core.sync(sync_folder).await.map_err(|f| f.to_string());
                // Ist der Abgleich gescheitert, die Liste trotzdem aus der
                // Datenbank zeigen. Was beim letzten Mal ankam, ist mehr als
                // nichts.
                let list = request.read(&core).await.map_err(|f| f.to_string());
                (sync, list)
            },
            move |this, (sync, list), window, cx| {
                if this.selected_folder.as_deref() != Some(id.as_str()) {
                    return;
                }
                match sync {
                    // Der Abgleich hat neue Post gebracht oder alte als
                    // gelesen gemeldet — die Zahlen an den Ordnern ziehen nach,
                    // und die Texte der neuesten Mails werden vorgeladen.
                    Ok(_) => {
                        this.refresh_folders(window, cx);
                        this.preload(id.clone(), window, cx);
                    }
                    Err(reason) => {
                        tracing::warn!(%reason, "Abgleich fehlgeschlagen");
                        this.hint = Some(reason);
                    }
                }
                // Erst jetzt „Gesendet“: Der Eingang ist da.
                if std::mem::take(&mut this.sent_due) {
                    this.sync_sent(window, cx);
                }
                this.loading = false;
                match list {
                    // Während des Abgleichs wurde gefiltert, sortiert oder
                    // weitergeblättert.
                    Ok(_) if !this.request_is_current(&asked) || this.request_too_short(&asked) => {
                        this.reload_list(window, cx)
                    }
                    Ok(list) => {
                        tracing::info!(count = list.page.rows.len(), "Gesprächsliste da");
                        this.adopt_list(list);
                    }
                    Err(reason) => {
                        tracing::warn!(%reason, "Gesprächsliste fehlgeschlagen");
                        this.hint = Some(reason);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Die Texte der neuesten Mails eines Ordners im Hintergrund holen.
    /// Wer dann eine öffnet, wartet nicht auf den Server. Scheitert das, ist
    /// nichts verloren: Beim Öffnen wird ohnehin nachgeholt.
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
                    tracing::info!(count, "Texte vorgeladen");
                    // An wen ein Entwurf von anderswo geht, steht erst in
                    // seinem Text. Ebenso das Absenderbild von Gesendetem und
                    // von Mails, deren Name beim Abgleich nicht ankam. Nicht
                    // nach der Rolle des Ordners fragen: Ohne SPECIAL-USE hat
                    // „Sent“ keine.
                    this.reload_list(window, cx);
                }
                Err(error) => tracing::warn!(%error, "Vorladen fehlgeschlagen"),
            },
        );
    }

    fn choose_thread(&mut self, thread_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder_id) = self.selected_folder.clone() else {
            return;
        };
        self.open_thread(folder_id, thread_id, window, cx);
    }

    /// Öffnet ein Gespräch aus einem bestimmten Ordner — für Suchtreffer,
    /// die aus jedem Ordner des Kontos kommen können.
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
        // Eine offene Maske steht, wo das Gespräch erscheinen soll. Sie geht
        // in die Entwürfe; nur während des Sendens bleibt sie.
        if self.row_is_form(&thread_id) || !self.close_compose(window, cx) {
            return;
        }
        if self.is_drafts(&folder_id) {
            return self.open_draft(core, folder_id, thread_id, window, cx);
        }
        self.thread_folder = Some(folder_id.clone());
        self.selected_thread = Some(thread_id.clone());
        self.messages.clear();
        self.expanded.clear();
        self.quotes_open.clear();
        self.history_open.clear();
        self.signature_open.clear();
        self.bundle_open = false;
        self.scroll_target = None;
        self.folded.clear();
        self.images.clear();
        self.remote_images.clear();
        self.clear_image_state();
        self.link_question = None;
        self.selection_original = None;
        self.drag = None;
        self.pointer_target = None;
        self.thread_loading = true;
        // Was noch unterwegs ist, gehört zum vorigen Stand.
        self.thread_state += 1;
        self.thread_again = false;
        self.hint = None;
        cx.notify();
        tracing::info!(%thread_id, "Gespräch angefragt");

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
                tracing::info!(count = messages.len(), "Gespräch da");
                self.expanded = timeline::open_on_opening(&messages, &self.expanded);
                // Dorthin rollen, wo man weiterliest. Kind 0 der Spalte ist
                // der Betreff, danach kommen die Glieder.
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

                // Geöffnet heisst gelesen — aber nur, was vorher ungelesen
                // war. Sonst landet bei jedem Öffnen ein überflüssiger
                // Auftrag in der Warteschlange. Und nur, was hier ankam:
                // Kam seit der Anfrage noch etwas dazu, hat es niemand
                // gesehen.
                self.messages_seen(unread_ids, window, cx);
                if std::mem::take(&mut self.thread_again) {
                    self.reload_thread(window, cx);
                }
            }
            Err(reason) => {
                tracing::warn!(%reason, "Gespräch fehlgeschlagen");
                self.hint = Some(reason);
            }
        }
    }

    fn current_line(&self) -> Option<&ThreadSummary> {
        let id = self.selected_thread.as_deref()?;
        // Aus der Liste, wenn es aus dem gewählten Ordner stammt und dort
        // steht; sonst aus den Suchtreffern — die Liste zeigt nur die
        // neuesten Gespräche, ein Treffer kann älter sein.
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

    /// Der Betreff des offenen Gesprächs. Fällt seine Zeile aus Liste und
    /// Treffern (anderswo gelöscht oder verschoben), bleibt der Text stehen
    /// — dann auch mit Überschrift.
    fn thread_subject(&self) -> Option<&str> {
        self.current_line()
            .map(|row| row.subject.as_str())
            .or_else(|| self.messages.last().map(|n| n.subject.as_str()))
    }

    /// Der Suchtreffer, dessen Gespräch offen ist.
    fn search_hit_open(&self) -> Option<&SearchHit> {
        let id = self.selected_thread.as_deref()?;
        let folder = self.thread_folder.as_deref()?;
        self.search_result
            .as_ref()?
            .hits
            .iter()
            .find(|hits| hits.row.thread_id == id && hits.folder_id == folder)
    }

    /// Die Zeilen eines Gesprächs in Liste UND Suchtreffern — eine Flagge,
    /// die man setzt, soll an beiden Stellen sofort stimmen.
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

    /// Kern, Ordner und Gespräch — die drei braucht jede Aktion an einem
    /// geöffneten Gespräch.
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

    /// Öffnet die Schreibmaske. Ohne Bezug eine neue Mail aus dem gewählten
    /// Konto, mit Bezug eine Antwort oder Weiterleitung auf diese Nachricht.
    fn open_compose(
        &mut self,
        kind: ComposeKind,
        reference: Option<String>,
        to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(core), Some(account_id)) = (self.core.clone(), self.selected_account.clone())
        else {
            self.hint = Some("Erst ein Postfach wählen.".to_owned());
            cx.notify();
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
            |this, result, window, cx| match result {
                Ok(template) => {
                    // Ein zweiter Klick, während die Vorlage unterwegs war.
                    if this.close_compose(window, cx) {
                        let account_id = template.account_id.clone();
                        this.compose = Some(ComposeForm::from_template(template, to, window, cx));
                        this.load_signature(account_id, window, cx);
                    }
                }
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    /// Die Dateiauswahl des Systems, mehrere auf einmal. Gelesen wird auf
    /// der Kern-Laufzeit, nicht im Fenster: Eine große Datei von einem
    /// Netzlaufwerk soll die Oberfläche nicht einfrieren.
    fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Anhängen".into()),
        });
        // Das Fenster der Auswahl gehört zu dieser Maske, nicht zur nächsten.
        let meant = self
            .compose
            .as_ref()
            .map(|compose_form| compose_form.draft.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let paths = match selection.await {
                Ok(Ok(Some(paths))) => paths,
                // Abgebrochen.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Dateiauswahl");
                    this.update(cx, |this, cx| {
                        this.hint = Some(format!("Die Dateiauswahl ging nicht auf: {error}"));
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
            self.hint = Some("Die Anhänge werden noch gelesen.".to_owned());
            cx.notify();
            return;
        }
        if drafts::without_own_text(
            compose_form.kind,
            &compose_form.text.read(cx).document().as_text(),
        ) && compose_form.kind != ComposeKind::Forward
        {
            self.hint = Some("Die Nachricht ist leer.".to_owned());
            cx.notify();
            return;
        }
        let account_id = compose_form.account_id.clone();
        self.hint = None;
        // Gesendet wird der Entwurf. Stürzt die App dabei ab, ist er noch da.
        let Some(draft_id) = self.draft_for_sending(cx) else {
            return;
        };
        if let Some(compose_form) = self.compose.as_mut() {
            compose_form.running = true;
        }
        cx.notify();

        // Danach abgleichen und neu lesen: Liste UND offenes Gespräch. Sonst
        // steht die eigene Antwort zwar im Verlauf, die Liste zählt aber
        // weiter eine Nachricht zu wenig.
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
                    tracing::info!("Mail gesendet");
                    // Die Maske erst NACH dem Erfolg schliessen. Wer sie
                    // vorher schliesst, verliert den Text, wenn der Server
                    // ablehnt.
                    this.compose = None;
                    this.hint = Some("Gesendet.".to_owned());
                    if let (Some(list), Some(request)) = (list, asked)
                        && this.request_is_current(&request)
                        && !this.request_too_short(&request)
                    {
                        this.adopt_list(list);
                    }
                    if let Some(messages) = history {
                        this.thread_ready(Ok(messages), window, cx);
                    }
                    // Die Kopie des Entwurfs beim Server ist überholt.
                    this.drafts_to_server(account_id, window, cx);
                }
                Err(reason) => {
                    tracing::warn!(%reason, "Senden fehlgeschlagen");
                    if let Some(compose_form) = this.compose.as_mut() {
                        compose_form.running = false;
                    }
                    // Was währenddessen getippt wurde, ist noch ungesichert.
                    this.after_failed_send(window, cx);
                    this.hint = Some(reason);
                }
            },
        );
    }

    /// Einzelne Nachrichten des offenen Gesprächs als gelesen merken. Das
    /// Gespräch selbst bleibt ungelesen, solange noch eine es ist.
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

    /// Wie `flag_set` — und das offene Gespräch noch einmal lesen:
    /// Ein Nachladen, das sich mit der Flagge überschnitt, wurde verworfen.
    fn seen_set(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flag_set(result, window, cx);
        self.reload_thread(window, cx);
    }

    /// Gelesen oder ungelesen — für das offene Gespräch (Werkzeugleiste)
    /// oder das, auf das ein Rechtsklick zeigt.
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
        // Die Liste gleich mitziehen, damit der Punkt sofort umspringt — der
        // Kern hat lokal schon geschrieben.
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
                    "als gelesen markiert"
                } else {
                    "als ungelesen markiert"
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
                    "markiert"
                } else {
                    "nicht mehr markiert"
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
            // Gelesen oder nicht ändert die Zahl an den Ordnern.
            Ok(()) => self.refresh_folders(window, cx),
            Err(reason) => {
                tracing::warn!(%reason, "Flagge nicht gesetzt");
                self.hint = Some(reason);
                // Some may have gone through (#11780): show the real state,
                // not the one the list assumed.
                self.refresh_folders(window, cx);
                self.reload_list(window, cx);
            }
        }
    }

    /// Die Zahlen an den Ordnern nachziehen — aus der eigenen Datenbank,
    /// nicht vom Server. Die Ordnerliste selbst bleibt, wie sie ist.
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

    /// Noch kein Öffnen im Browser: Das ist ein Schritt nach draussen, und er
    /// gehört ausdrücklich gewollt. Bis dahin wird wenigstens sichtbar, WOHIN
    /// ein Verweis führt — bei Post von Fremden ist das die wichtigere Hälfte.
    /// Ein Verweis wird nicht sofort geöffnet. Erst steht das echte Ziel da
    /// — der sichtbare Text eines Verweises sagt nichts darüber, wohin er
    /// führt, und genau davon lebt jede Phishing-Mail.
    ///
    /// `text` ist, was der Verweis sichtbar zeigt — nennt er eine andere
    /// Domain als die, zu der er führt, warnt die Rückfrage.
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
            // Damit Esc die Rückfrage schliesst.
            window.focus(&self.focus_handle, cx);
        } else {
            self.hint = Some(format!("„{target}“ wird nicht geöffnet."));
        }
        cx.notify();
    }

    /// Eine Karte auf- oder zuklappen. Aufgeklappt heisst gelesen — nur
    /// diese Nachricht, nicht die anderen neuen daneben.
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

    /// Zeigt oder verbirgt den zitierten Verlauf einer Nachricht.
    fn toggle_history(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.history_open.remove(&message_id) {
            self.history_open.insert(message_id.clone());
        }
        self.redraw(&message_id);
        cx.notify();
    }

    /// Zeigt die wiederholte Signatur ganz oder wieder als eine Zeile.
    fn toggle_signature(&mut self, message_id: String, cx: &mut Context<Self>) {
        if !self.signature_open.remove(&message_id) {
            self.signature_open.insert(message_id.clone());
        }
        self.redraw(&message_id);
        cx.notify();
    }

    /// Die Originalansicht beim nächsten Zeichnen neu anfordern — mit der
    /// Fassung, die dann gilt.
    fn redraw(&mut self, message_id: &str) {
        if let Some(original) = self.originals.get_mut(message_id) {
            original.requested = (0.0, 0.0, 0, false);
        }
    }

    /// Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
    /// wiederholte Signatur — je nachdem, was aufgeklappt ist. `None`: alles.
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

    /// Dasselbe als Dokument für die schlichte Ansicht.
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

    /// Ein Bild holen: `cid:` aus der Mail, alles andere vom fremden Server.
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
                    None => tracing::debug!(ty = %content.media_type, "Bildformat unbekannt"),
                },
                Err(reason) => tracing::warn!(%reason, "Bild nicht ladbar"),
            },
        );
    }

    /// Fremde Bildadressen einer Nachricht: die aus dem flachen Dokument
    /// und die, nach denen die Originalansicht gefragt hat (dort kommen
    /// Hintergrundbilder aus CSS dazu, die das Dokument nicht kennt).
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

    /// Die Originalansicht für eine Breite anfordern — aus dem Messen der
    /// Fläche heraus, also bei jeder Breitenänderung des Fensters.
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

        // Originale von Nachrichten, die nicht mehr offen sind, freigeben —
        // ein Newsletter belegt schnell zweistellige Megabyte an Pixeln.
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

        // Nur Bilder, die schon geladen sind: `cid:` immer, fremde nur nach
        // Zustimmung — ins `images`-Fach kommen sie ohnehin nur dann.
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
            // Abgebrochen heisst: ein neuerer Auftrag hat diesen überholt.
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
            "Originalansicht gezeichnet"
        );

        // Was das HTML wollte und wir haben dürfen: `cid:` aus der Mail,
        // fremde nur, wenn sie für diese Nachricht erlaubt wurden.
        let allowed = self.remote_images.contains(&message_id);
        let mut fetch = Vec::new();
        for source in missing_sources {
            let foreign = !source.starts_with("cid:");
            // `blob:`, `file:`, relative Pfade: Das lädt niemand, auch nach
            // Zustimmung nicht — der Rahmen bleibt (#11546).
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

    /// Öffnen legt den Anhang in den Zwischenspeicher und übergibt ihn dem
    /// System; Speichern legt ihn in den Download-Ordner.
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
                        this.hint = Some(format!("Gespeichert: {}", target.display()));
                    } else {
                        cx.open_with_system(&target);
                    }
                }
                Err(reason) => this.hint = Some(reason),
            },
        );
    }

    /// Öffnet die Einstellungen — für ein Konto oder, mit `None`, für ein
    /// neues.
    fn open_settings(
        &mut self,
        account_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Wird gerade gesendet, bleibt die Maske dahinter stehen.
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
                        // Inzwischen ein anderes Konto gewählt? Dann gehört
                        // die Antwort nicht mehr in dieses Formular.
                        if settings.account_id.as_deref() != Some(account.id.as_str()) {
                            return;
                        }
                        settings.protocol = account.protocol;
                        settings.tls_mode = account.connection.tls_mode;
                        settings.auth_method = account.connection.auth_method;
                        settings.provider = account.connection.provider;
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

    /// IMAP oder JMAP. Steht im Portfeld noch der Standardport des anderen
    /// Protokolls, wird er mitgetauscht — einen eigenen Port lässt das
    /// Umschalten stehen.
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

    /// TLS oder STARTTLS beim Lesen. Steht im Portfeld noch der übliche
    /// Port der anderen Art (993 / 143), wird er mitgetauscht — einen
    /// eigenen Port lässt die Wahl stehen.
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

    /// Prüft, was im Formular steht — vor dem Speichern. Bei einem
    /// bestehenden Konto gilt ein leeres Passwortfeld als „das gespeicherte".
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
                settings.hint = Some("Ohne Passwort geht es nicht.".to_owned());
            }
            cx.notify();
            return;
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.running = true;
            settings.hint = None;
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
                core.set_signature(id.clone(), Some(signature))
                    .await
                    .map_err(|error| error.to_string())?;
                // Die Klartext-Signatur bleibt in jedem Fall gespeichert;
                // welche gilt, entscheidet die Art.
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
                // Gleich prüfen und das Ergebnis merken: Sonst stünde ein
                // eben erfolgreich geprüftes Konto als „nicht geprüft" da.
                let health = core
                    .check_connection(id.clone())
                    .await
                    .map_err(|error| error.to_string())?;
                Ok::<_, String>((id, health))
            },
            |this, result, window, cx| {
                let Some(settings) = this.settings.as_mut() else {
                    return;
                };
                settings.running = false;
                match result {
                    Ok((id, health)) => {
                        settings.check = Some(health);
                        let was_new = settings.account_id.is_none();
                        settings.account_id = Some(id.clone());
                        settings.hint =
                            Some(if was_new { "Angelegt." } else { "Gespeichert." }.to_owned());
                        // Das Passwort liegt jetzt im Tresor und hat im Feld
                        // nichts mehr verloren.
                        this.fields
                            .password
                            .update(cx, |field, cx| field.set_value("", window, cx));
                        // Der Server kann ein anderer sein.
                        this.other_accounts.remove(&id);
                        this.load_accounts(window, cx);
                        this.load_signature(id.clone(), window, cx);
                        // Neues Konto oder das offene: Ordner neu lesen. Der
                        // Server kann sich geändert haben.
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
                    this.hint = Some("Konto entfernt.".to_owned());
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
        let root = self.follow_drag(h_flex(), cx);
        root.size_full()
            .track_focus(&self.focus_handle)
            .key_context("Mailbox")
            .on_action(cx.listener(|this, _: &OpenSearch, window, cx| this.open_search(window, cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                // Zuerst schliesst Esc die Rückfrage vor einem Verweis.
                if this.link_question.take().is_some() {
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
            // Die Einstellungen haben ihre eigene Navigation (#11742).
            .when(self.settings.is_none(), |row| {
                row.child(self.column_accounts(cx))
            })
            .when(self.settings.is_some(), |row| {
                row.child(self.column_settings(cx))
            })
            .when(self.settings.is_none(), |row| {
                row.child(self.column_threads(cx))
                    .child(if self.compose.is_some() {
                        self.column_compose(cx).into_any_element()
                    } else if self.selected_thread.is_some() {
                        self.column_thread(window, cx).into_any_element()
                    } else {
                        self.column_empty(cx).into_any_element()
                    })
            })
    }
}

impl Mailbox {
    /// Die Seitenleiste: oben „Neue E-Mail", darunter je Konto seine
    /// Ordner, unten die Einstellungen. Systemordner zuerst und in fester
    /// Reihenfolge — ein Posteingang, der je nach Anbieter mal oben und mal
    /// zwischen „Junk" und „Archiv" steht, muss man jedes Mal suchen.
    fn column_accounts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.settings.is_some();
        // Dann steht rechts kein Ordner, und keiner ist hervorgehoben.
        let without_folders = is_open;
        let mut list = v_flex().gap_4().px_2().pb_3();

        if self.accounts.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .child(quiet("Noch kein Konto eingerichtet.", cx)),
            );
        }

        for (index, account) in self.accounts.iter().enumerate() {
            let chosen = self.selected_account.as_deref() == Some(account.id.as_str());
            let id = account.id.clone();
            let log_in = matches!(account.health, Health::LoginRequired { .. });
            let broken = log_in || matches!(account.health, Health::Broken { .. });

            let expanded = self.sidebar_collapse.is_open(&account.id);
            // Sein offener Ordner ist nicht zu sehen: Dann zeigt der Kopf,
            // in welchem Konto man ist.
            let here = chosen && !expanded && !without_folders;
            let unread = if expanded {
                0
            } else {
                self.account_unread(&account.id)
            };
            let collapse_button = self.collapse_button(index, account, cx);
            let theme = cx.theme();

            let header = h_flex()
                .id(("konto", index))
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
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if here {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .child(account.label.clone()),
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
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.settings.is_some() {
                        this.open_settings(Some(id.clone()), window, cx);
                    }
                    this.collapse_account(&id, true, window, cx);
                    this.choose_account(id.clone(), window, cx)
                }));

            let mut group = v_flex().gap_px().child(header);
            if log_in {
                // Das Konto steht still, bis jemand etwas tut — das gehört
                // dorthin, wo man hinsieht, nicht nur in die Einstellungen.
                let id = account.id.clone();
                group = group.child(
                    h_flex().px_2().pb_1().child(
                        Button::new(("neu-anmelden", index))
                            .outline()
                            .xsmall()
                            .label("Neu anmelden")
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
                let mut strip: Vec<&FolderInfo> = self.folders_of(&account.id).iter().collect();
                strip.sort_by(|a, b| {
                    folder_rank(&a.role)
                        .cmp(&folder_rank(&b.role))
                        .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
                });
                // Under the account one small step to the right, and one
                // more per level of subfolders (#11775, `folder_tree.rs`).
                for (folder, level) in folder_tree::tree(&strip) {
                    let folder_open = !without_folders
                        && self.selected_folder.as_deref() == Some(folder.id.as_str());
                    // Entwürfe zählt man, gelesen oder nicht; überall sonst
                    // zählt, was noch keiner angesehen hat.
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
                "Einstellungen".to_owned(),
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

        let new = Button::new("neue-mail")
            .primary()
            .w_full()
            .icon(Symbol::SquarePen)
            .label("Neue E-Mail")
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
            .child(div().p_3().child(new))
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
            .child(self.divider(pane_widths::Edge::Sidebar, cx))
    }

    /// Eine Zeile der Seitenleiste: Symbol, Name, rechts die Zahl.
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

    /// Die Gesprächsliste. Hier entscheidet sich, ob die App schnell ist: Ein
    /// Ordner mit 40.000 Nachrichten darf keine 40.000 Zeilen bauen, sondern
    /// nur die sichtbaren. `uniform_list` tut genau das — alle Zeilen sind
    /// gleich hoch, also rechnet die Liste aus der Bildlaufposition aus,
    /// welche zu bauen sind.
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
                    quiet(format!("{unread} ungelesen"), cx)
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
                Input::new(&self.search_field)
                    .small()
                    .prefix(Icon::new(Symbol::Search).xsmall())
                    .cleanable(true),
            );

        if let Some(result) = &self.search_result {
            let count = result.hits.len();
            let list = if count == 0 {
                div()
                    .p_4()
                    .child(quiet(
                        if result.local_only {
                            "Keine Treffer in den Mails, die hier liegen."
                        } else {
                            "Keine Treffer, auch nicht auf dem Server."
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
                .flex_1()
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
                        .child("Suche"),
                )
                .child(quiet(
                    match count as u32 {
                        0 => "keine Treffer".to_owned(),
                        1 => "1 Treffer".to_owned(),
                        SEARCH_HITS => format!("die neuesten {SEARCH_HITS}"),
                        n => format!("{n} Treffer"),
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
                .child(list)
                .child(self.server_search_bar(cx))
                .child(self.divider(pane_widths::Edge::List, cx));
        }

        let empty = if self.selected_folder.is_none() {
            Some("Kein Ordner gewählt.".to_owned())
        } else if self.loading {
            Some("lädt…".to_owned())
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
            .flex_1()
            .into_any_element(),
        };

        // Ungezogen wächst die Liste mit dem Fenster, in Grenzen
        // (`pane_widths.rs`); gezogen hat sie die Breite, die man ihr gab.
        v_flex()
            .w(px(self.widths().list))
            .h_full()
            .flex_shrink_0()
            .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
            // Bei einer Auswahl tritt ihre Leiste an die Stelle des Kopfs —
            // gleich hoch, damit keine Zeile unter dem Zeiger wegrutscht.
            .child(match self.selection_bar(cx) {
                Some(selection) => selection,
                None => header.into_any_element(),
            })
            .child(search_row)
            .children(self.filter_bar(cx))
            .children(self.calendar_row(cx))
            .child(list)
            .children(self.undo_bar(cx))
            .child(self.divider(pane_widths::Edge::List, cx))
    }

    /// Unter den Treffern: der Knopf für die Suche beim Server, solange nur
    /// hier gesucht ist; danach, was sie ergeben hat.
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
                .child(quiet("Suche auf dem Server …", cx))
                .into_any_element();
        }
        if result.local_only {
            return sidebar
                .child(
                    Button::new("auf-dem-server-suchen")
                        .outline()
                        .xsmall()
                        .icon(Icon::new(Symbol::Search))
                        .label("Auch auf dem Server suchen")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.search_on_server(window, cx)),
                        ),
                )
                .child(quiet("oder Enter", cx))
                .into_any_element();
        }
        let text = if result.not_searched_folders.is_empty() {
            "Auch auf dem Server gesucht.".to_owned()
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
            format!(
                "Auch auf dem Server gesucht — nicht in {}.",
                names.join(", ")
            )
        };
        sidebar.child(quiet(text, cx)).into_any_element()
    }

    /// Eine Zeile der Suchtreffer: Betreff mit hervorgehobenen Wörtern, der
    /// Ordner, in dem das Gespräch liegt, und ein Ausschnitt um den ersten
    /// Treffer im Text.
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
            // Ein Treffer ist immer genau ein Gespräch: Die Auswahl gilt nur
            // in der Liste.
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

        // Ungelesen zeigt ein Punkt in eigener Spalte, nicht nur Fettdruck:
        // Fettdruck allein ist für manche Leute kein Unterschied. Die Spalte
        // bleibt auch ohne Punkt frei, damit die Betreffs untereinander
        // anfangen.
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
                                // Was schläft, zeigt, wann es wiederkommt.
                                Some(until) => h_flex()
                                    .flex_shrink_0()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(theme.warning)
                                    .child(Icon::new(Symbol::AlarmClock).xsmall())
                                    .child(format!("bis {}", timestamp(until))),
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
        // Rechtsklick: Aktionen für diese Zeile (oder die Auswahl, zu der
        // sie gehört), nicht für das offene Gespräch.
        match self.target_row(position) {
            Some(target) => row
                .context_menu(Self::build_context_menu(cx.entity().downgrade(), target))
                .into_any_element(),
            None => row.into_any_element(),
        }
    }

    /// Die geöffnete Post: oben die Werkzeugleiste, darunter der Betreff
    /// und die Nachrichten, älteste zuerst — ein Verlauf liest sich von oben
    /// nach unten.
    ///
    /// Die Spalte füllt, was neben der Liste frei ist, und wächst mit dem
    /// Fenster — so wie in Outlook oder Thunderbird. Eine feste Höchstbreite
    /// liess sie auf einem breiten Schirm schmal stehen, während daneben
    /// Platz lag (Bastian, 14.12.2026).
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

        // Antworten in der Leiste meint die letzte aufgeklappte Nachricht —
        // wer auf eine andere antworten will, nimmt die Knöpfe an ihr. Nicht
        // einfach die letzte: Die kann gerade erst gekommen sein, und dann
        // ginge die Antwort an jemanden, dessen Mail niemand gelesen hat.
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
                "Antworten",
                ComposeKind::Reply,
                cx,
            ))
            .when(several, |sidebar| {
                sidebar.child(reply(
                    "allen",
                    Symbol::ReplyAll,
                    "Allen antworten",
                    ComposeKind::ReplyAll,
                    cx,
                ))
            })
            .child(reply(
                "weiterleiten",
                Symbol::Forward,
                "Weiterleiten",
                ComposeKind::Forward,
                cx,
            ))
            .child(separator_line(cx))
            .child(
                tool("archivieren", Symbol::Archive, "Archivieren").on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.clear_away(FolderRole::Archive, target, window, cx)
                        }
                    },
                )),
            )
            .child(
                tool("papierkorb", Symbol::Trash, "In den Papierkorb").on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.clear_away(FolderRole::Trash, target, window, cx)
                        }
                    },
                )),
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
                        "Als gelesen markieren"
                    } else {
                        "Als ungelesen markieren"
                    },
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(target) = this.toolbar_target() {
                        this.set_seen(is_unread, target, window, cx)
                    }
                })),
            )
            .child(
                Button::new("markieren")
                    .ghost()
                    .small()
                    .when(is_flagged, |button| {
                        button.icon(Icon::new(Symbol::StarFill).text_color(cx.theme().warning))
                    })
                    .when(!is_flagged, |button| button.icon(Symbol::Star))
                    .tooltip(if is_flagged {
                        "Markierung entfernen"
                    } else {
                        "Markieren"
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(target) = this.toolbar_target() {
                            this.text_selection(!is_flagged, target, window, cx)
                        }
                    })),
            )
            .children(self.summarize_button(cx))
            .child(div().flex_1())
            .child(
                tool("schliessen", Symbol::X, "Schließen")
                    .on_click(cx.listener(|this, _, _window, cx| this.back(cx))),
            );

        // Kein Innenabstand an der Spalte: Die Originalansicht einer Mail
        // reicht bis an die Kanten (wie in Outlook und Thunderbird). Den
        // Abstand tragen Betreff, Köpfe und Texte selbst.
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
        // Die Glieder sind unmittelbare Kinder der rollenden Spalte, damit
        // `timeline_scroll` zu einem von ihnen rollen kann. Kind 0 ist der
        // Betreff, darunter eine Zusammenfassung (`assistant.rs`) — über der
        // Linie, nicht als Glied auf ihr.
        let mut content: Vec<AnyElement> = vec![
            div()
                .px_8()
                .pb_4()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_normal()
                .child(subject)
                .children(self.summary_card(cx))
                .into_any_element(),
        ];

        if self.messages.is_empty() {
            content.push(
                div()
                    .px_8()
                    .child(quiet(
                        if self.thread_loading {
                            "lädt…"
                        } else {
                            // Nicht „lädt…": Ein leeres Ergebnis ist ein Befund, kein
                            // Zwischenstand. Wer hier ewig „lädt…" zeigt, lässt den
                            // Benutzer auf etwas warten, das nie kommt.
                            "Keine Nachrichten in diesem Gespräch."
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }

        // Ein Verlauf von oben nach unten (#11760, `history.rs`): eine Linie
        // durch die Absenderkreise, eine Zeile je neuem Tag.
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
                    timeline::day_row(*on, cx).mt_2(),
                    timeline::DAY_ROW_MIDDLE + 8.0,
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
                        self.card_open(*position, message, is_last, (top, bottom), cx)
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
                    .pt_6()
                    .when(!ends_in_original, |column| column.pb_10())
                    // Ein Druck ausserhalb jeder Originalansicht beginnt
                    // vielleicht eine Auswahl in der schlichten: Die
                    // Markierung im Original geht dann.
                    // Wer selbst rollt oder klickt, bestimmt, wo es steht.
                    .on_scroll(cx.listener(|this, _: &ScrollEvent, _window, _cx| {
                        this.scroll_target = None;
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.scroll_target = None;
                            if !this.in_an_original(event.position) {
                                this.clear_original_selection(None, window, cx);
                            }
                        }),
                    )
                    .children(content)
                    .context_menu(move |menu, window, cx| {
                        let in_original = this
                            .upgrade()
                            .is_some_and(|this| this.read(cx).selection_original.is_some());
                        let flagged =
                            in_original || gpui_kit::base::TextSelection::has_selection(window, cx);
                        let this = this.clone();
                        menu.item(PopupMenuItem::new("Kopieren").disabled(!flagged).on_click(
                            move |_, window, cx| {
                                this.update(cx, |this, cx| this.copy(window, cx)).ok();
                            },
                        ))
                    }),
            )
            // Unter der Rückfrage stünde die Statuszeile nur im Weg.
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

    /// „3 ältere Nachrichten“: gelesene zwischen der ersten und den letzten
    /// beiden. Die Linie des Verlaufs setzt hier aus, drei Punkte stehen
    /// für das, was dazwischen liegt. Ein Klick löst das Bündel für dieses
    /// Gespräch auf.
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
            .h(px(40.0))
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
                    .child(if count == 1 {
                        "1 ältere Nachricht".to_owned()
                    } else {
                        format!("{count} ältere Nachrichten")
                    })
                    .child(Icon::new(Symbol::ChevronDown).xsmall()),
            )
            .on_click(cx.listener(|this, _, _window, cx| {
                this.bundle_open = true;
                cx.notify();
            }));
        div().child(row)
    }

    /// Eine zugeklappte Nachricht: Absender, Anfang des Textes, Zeit.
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
        // Ungelesen wie in der Liste: ein Punkt, nicht nur Fettdruck. Er
        // steht am Rand, damit die Absender untereinander bleiben.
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
            .py_3()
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

    /// Eine ausgeklappte Nachricht. Ein Klick auf den Kopf klappt sie zu.
    fn card_open(
        &self,
        position: usize,
        message: &MessageInfo,
        is_last: bool,
        (top, bottom): (bool, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        let id = message.id.clone();
        let show_quotes = self.quotes_open.contains(&message.id);
        let theme = cx.theme().colors;

        let mut recipients = Vec::new();
        if !message.to.is_empty() {
            recipients.push(format!("an {}", address_field(&message.to)));
        }
        if !message.cc.is_empty() {
            recipients.push(format!("Kopie {}", address_field(&message.cc)));
        }

        // Textmails bleiben Text, HTML-Mails werden gezeichnet. Welche
        // Form vorliegt, hat der Kern entschieden. Der Umschalter steht im
        // Kopf bei Datum und Knöpfen, nicht über der Mail.
        let is_html = matches!(message.body, mail_core::Body::Html { .. });
        let in_original = is_html && self.original_view;
        let view_button = Button::new(("ansicht", position))
            .ghost()
            .xsmall()
            .label(if self.original_view {
                "Schlichte Ansicht"
            } else {
                "Originalansicht"
            })
            .on_click(cx.listener(|this, _, _window, cx| {
                this.original_view = !this.original_view;
                cx.notify();
            }));

        // Wird die Spalte zu schmal für Name, Datum und Knöpfe nebeneinander,
        // rutschen Datum und Knöpfe in eine eigene Zeile, statt den Namen auf
        // nichts zu drücken.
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
                            // Kürzen statt überlaufen: In einer schmalen
                            // Spalte schöbe sich der Name sonst unter Datum
                            // und Knöpfe.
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
                    .when(is_html, |group| group.child(view_button))
                    .child(
                        div()
                            .pr_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(timeline::time_of_day(message.sent_at)),
                    )
                    .child(self.message_buttons(position, message, cx)),
            );

        // Aufbau wie die Leseansicht von Outlook und Thunderbird: oben der
        // Kopf (Absender, Empfänger, Datum, Knöpfe, Anhänge) mit Abstand zum
        // Rand, darunter die Mail. Ihre Originalansicht reicht bis an die
        // Kanten der Spalte — kein Blatt, keine Rundung —, ihr eigener
        // Hintergrund ist die Fläche. Text und schlichte Ansicht stehen
        // unter dem Namen, nicht unter dem Bild: So bildet die linke Kante
        // des Textes eine Linie über alle Nachrichten.
        let indented = || div().px_8().pl(px(32.0 + AVATAR + 12.0));
        let mut preamble = v_flex().gap_3();
        let mut preamble_empty = true;

        // Betreff nur, wenn er sich vom Gesprächsbetreff unterscheidet —
        // sonst steht zwölfmal dasselbe untereinander.
        if self.thread_subject() != Some(message.subject.as_str()) {
            preamble_empty = false;
            preamble = preamble.child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(message.subject.clone()),
            );
        }

        // Anhänge gehören zum Kopf (Outlook): Unter einer langen Mail sähe
        // sie niemand.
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
                                "Öffnen",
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
                                "In Downloads speichern",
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

        let images_bar = self.images_bar(position, message, cx);
        let fold_row = self.fold_bar(position, message, cx);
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
            .child(div().px_8().pt_4().pb_3().child(header))
            .when(!preamble_empty, |card| {
                card.child(indented().pb_3().child(preamble))
            })
            .children(images_bar)
            // Über der Mail, wie die Bilderleiste: Dort steht sie auf dem
            // Grund der App und nicht auf dem fremden der Mail, und bei
            // aufgeklapptem Verlauf bleibt „ausblenden“ in Reichweite.
            .children(fold_row);
        let own = message.from_me.then(|| own_reason(cx));
        let line = theme.border;

        // Im Original reicht die Mail bis an die Kanten und deckt die Spalte
        // der Linie: Die Linie läuft durch den Kopf bis an die Mail und setzt
        // unter ihr wieder an. Text und schlichte Ansicht lassen die Spalte
        // frei, dort läuft sie durch.
        if !in_original {
            return timeline::rail(
                v_flex()
                    .when_some(own, |card, reason| card.bg(reason))
                    .child(header_part)
                    .child(mail)
                    .pb_4(),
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
            // Endet das Gespräch mit dieser Mail im Original, reicht ihr
            // Grund bis an den unteren Rand der Spalte (Outlook, Thunderbird)
            // — sonst endete eine kurze Mail als Fläche mitten in der Spalte,
            // und die Ansicht läse wieder wie eine Karte. Antworten steht im
            // Kopf und in der Werkzeugleiste, nicht noch einmal darunter.
            .when(is_last, |card| card.flex_1())
            .child(mail)
            .when(!is_last, |card| card.pb_4())
    }

    /// Auf wen eine Nachricht antwortet — nur, wenn es nicht die direkt
    /// darüber ist. Dort versteht es sich von selbst; ein Hinweis an jeder
    /// Zeile wäre Lärm. Nötig ist er, wo ein Seitenstrang beginnt.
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
            "auf deine Nachricht".to_owned()
        } else {
            format!("auf {}", name_or_address(&target.from))
        })
    }

    /// Über einer offenen Nachricht, gebaut wie die Bilderleiste: was
    /// ausgeblendet ist und je ein Knopf, es zu zeigen. Nur, was der Kern
    /// als belegt gefaltet hat (`thread_with.rs`).
    fn fold_bar(
        &self,
        position: usize,
        message: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let quote_fold = message.quote_fold.as_ref()?;
        let history_open = self.history_open.contains(&message.id);
        let signature_open = self.signature_open.contains(&message.id);
        let history =
            quote_fold.without_quote.is_some().then(|| {
                let id = message.id.clone();
                let text = match (history_open, quote_fold.quoted_count) {
                    (true, _) => "Verlauf eingeblendet".to_owned(),
                    (false, 1) => {
                        "1 zitierte Nachricht ausgeblendet — sie steht oben im Gespräch".to_owned()
                    }
                    (false, count) => format!(
                        "{count} zitierte Nachrichten ausgeblendet — alle stehen oben im Gespräch"
                    ),
                };
                (
                    text,
                    Button::new(("verlauf", position))
                        .outline()
                        .xsmall()
                        .label(if history_open {
                            "Verlauf ausblenden"
                        } else {
                            "Verlauf zeigen"
                        })
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.toggle_history(id.clone(), cx)
                        })),
                )
            });
        // Bei offenem Verlauf steht die Mail ganz da, samt Signatur.
        let signature = quote_fold
            .signature_line
            .as_ref()
            .filter(|_| quote_fold.without_signature.is_some() && !history_open)
            .map(|row| {
                let id = message.id.clone();
                (
                    format!("Signatur wie zuvor: {row}"),
                    Button::new(("signatur", position))
                        .outline()
                        .xsmall()
                        .label(if signature_open {
                            "Signatur kürzen"
                        } else {
                            "Ganze Signatur"
                        })
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.toggle_signature(id.clone(), cx)
                        })),
                )
            });
        if history.is_none() && signature.is_none() {
            return None;
        }
        let theme = cx.theme();
        let mut sidebar = v_flex()
            .w_full()
            .gap_1()
            .px_8()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary);
        for (text, button) in signature.into_iter().chain(history) {
            sidebar = sidebar.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().flex_1().min_w_0().truncate().child(quiet(text, cx)))
                    .child(button),
            );
        }
        Some(sidebar)
    }

    /// Ein Klappknopf für zitierte Zeilen.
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
                "Zitat ausblenden".to_owned()
            } else if rows == 1 {
                "Zitat einblenden (1 Zeile)".to_owned()
            } else {
                format!("Zitat einblenden ({rows} Zeilen)")
            })
            .on_click(cx.listener(move |this, _, _window, cx| this.toggle_quotes(id.clone(), cx)))
            .into_any_element();
        // In einer Zeile für sich, links — sonst streckt die Spalte den
        // Knopf und die Beschriftung steht mitten im Text.
        h_flex().child(button).into_any_element()
    }

    /// Eine Textmail. Zitierte Zeilen („> …") sind eingeklappt, Adressen im
    /// Text anklickbar.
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

    /// Antworten, Allen antworten, Weiterleiten als Symbole im Kopf JEDER
    /// Nachricht, nicht nur der letzten. Wer auf die dritte von fünf
    /// antwortet, meint die dritte.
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
        // „Allen antworten" nur, wenn es mehr als einen gibt, dem man
        // antworten kann. Sonst ist es derselbe Knopf zweimal.
        let several = message.to.len() + message.cc.len() > 1;
        h_flex()
            .child(button(
                "antworten-an",
                Symbol::Reply,
                "Antworten",
                ComposeKind::Reply,
                cx,
            ))
            .when(several, |sidebar| {
                sidebar.child(button(
                    "allen-an",
                    Symbol::ReplyAll,
                    "Allen antworten",
                    ComposeKind::ReplyAll,
                    cx,
                ))
            })
            .child(button(
                "weiterleiten-an",
                Symbol::Forward,
                "Weiterleiten",
                ComposeKind::Forward,
                cx,
            ))
    }

    /// Die Schreibmaske. Steht dort, wo sonst das Gespräch steht: Man
    /// schreibt eine Mail nach der anderen, nicht drei nebeneinander.
    fn column_compose(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(compose_form) = &self.compose else {
            return div().into_any_element();
        };
        let title = match compose_form.kind {
            ComposeKind::New => "Neue E-Mail",
            ComposeKind::Reply => "Antworten",
            ComposeKind::ReplyAll => "Allen antworten",
            ComposeKind::Forward => "Weiterleiten",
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
                // Gescheitert muss auffallen; der Grund steht unten in der Maske.
                match display {
                    drafts::Display::Stored => quiet(
                        match compose_form.draft.saved_at() {
                            Some(at_time) => format!("Gespeichert · {at_time}"),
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
                tool("anhaengen", Symbol::Paperclip, "Dateien anhängen")
                    .on_click(cx.listener(|this, _, window, cx| this.choose_files(window, cx))),
            )
            .child(
                tool(
                    "maske-schliessen",
                    Symbol::X,
                    "Schließen — bleibt in „Entwürfe“",
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_compose(window, cx);
                })),
            )
            .child(
                Button::new("senden")
                    .primary()
                    .small()
                    .icon(Symbol::Send)
                    .loading(compose_form.running)
                    .label(if compose_form.running {
                        "sendet…"
                    } else {
                        "Senden"
                    })
                    .tooltip(concat!("Senden (", shortcut!("Enter"), ")"))
                    .on_click(cx.listener(|this, _, window, cx| this.send_compose(window, cx))),
            );

        let mut content = v_flex()
            .w_full()
            .children(
                self.sending_hint(cx)
                    .map(|hint| div().px_6().pt_4().child(hint)),
            )
            .child(drafts::header_row("Von", cx).child(div().text_sm().child(sender)))
            .child(
                drafts::header_row("An", cx)
                    .child(div().flex_1().child(drafts::header_field(&compose_form.to)))
                    .when(!compose_form.show_cc, |row| {
                        row.child(
                            Button::new("kopie-zeigen")
                                .ghost()
                                .xsmall()
                                .label("Cc")
                                .tooltip("Kopie an weitere Empfänger")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_header_row(true, window, cx)
                                })),
                        )
                    })
                    .when(!compose_form.show_bcc, |row| {
                        row.child(
                            Button::new("blindkopie-zeigen")
                                .ghost()
                                .xsmall()
                                .label("Bcc")
                                .tooltip("Blindkopie — sieht sonst niemand")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_header_row(false, window, cx)
                                })),
                        )
                    }),
            )
            .when(compose_form.show_cc, |content| {
                content.child(
                    drafts::header_row("Cc", cx)
                        .child(div().flex_1().child(drafts::header_field(&compose_form.cc))),
                )
            })
            .when(compose_form.show_bcc, |content| {
                content.child(
                    drafts::header_row("Bcc", cx).child(
                        div()
                            .flex_1()
                            .child(drafts::header_field(&compose_form.bcc)),
                    ),
                )
            })
            .child(
                drafts::header_row("Betreff", cx).child(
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
                            .tooltip("Entfernen")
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
            .child(quiet(concat!(shortcut!("Enter"), " sendet"), cx).text_xs())
            .child(div().flex_1())
            .child(self.compose_format_button(compose_form, cx))
            .child(
                Button::new("verwerfen")
                    .ghost()
                    .xsmall()
                    .icon(Symbol::Trash)
                    .label("Verwerfen")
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

    /// Zeichnet ein Dokument mit den Mitteln von GPUI.
    ///
    /// Die Zuordnung ist bewusst schlicht: Absatz, Überschrift, Listenpunkt,
    /// Zitat, Trennlinie, Bild, Tabellenzeile. Mehr kennt das Dokumentmodell
    /// nicht, und mehr braucht eine Mail nicht. Was ein Newsletter an
    /// Spaltenlayout mitbringt, wird zu einer Folge von Blöcken — lesbar,
    /// wenn auch nicht pixelgleich. Das ist der bewusste Preis dafür, keinen
    /// Browser im Fenster zu haben.
    /// Die Originalansicht: gerasterte Kacheln untereinander, darüber eine
    /// unsichtbare Messfläche. Ändert sich die Breite der Spalte, fordert
    /// die Messung neu an; bis das neue Bild da ist, steht das alte.
    /// Die Farbe, mit der die gezeichnete Mail unten endet — ihr Grund.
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
                // Nach einem Wechsel Hell/Dunkel neu zeichnen: Eine Mail mit
                // eigener dunkler Fassung sieht dann anders aus.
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
                // Bewegung und Loslassen im ganzen Fenster: Wer markiert,
                // zieht oft über den Rand der Mail hinaus.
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
            // Hand über Verweisen, Schreibmarke über Text (#734).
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
        // Die Mail füllt die Spalte bis an die Kanten, auf ihrem eigenen
        // Hintergrund (#11523, früher ein abgerundetes Blatt mit Rand: „lenkt
        // ab“). Im Dunkeln steht eine helle Mail damit als helle Fläche unter
        // dem dunklen Kopf — wie in Outlook und Thunderbird.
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
                    // Breiter als die Spalte (feste 600 Punkte, schmales
                    // Fenster): waagerecht rollen wie Thunderbird, statt
                    // abzuschneiden. Das Mausrad bleibt bei der Spalte; die
                    // Mail rollt mit der Leiste, waagerechtem Wischen oder
                    // Umschalt+Rad.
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
                .child(quiet("Wird gezeichnet …".to_owned(), cx)),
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
        // Wie viele Blöcke in Folge zitiert sind — für die Beschriftung des
        // Klappknopfs, der an Stelle des ersten steht.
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
                        // Zitate werden eingerückt UND mit einem Strich
                        // versehen: Einrückung allein geht beim Überfliegen
                        // unter, und bei vierfach gestapelten Verläufen
                        // bleibt sonst kein Platz mehr.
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
                    // `cid:`-Bilder kommen aus der Mail selbst und sind
                    // gleich da. Externe nur, wenn sie für diese Nachricht
                    // erlaubt wurden — sonst bleibt der Platzhalter.
                    match self.images.get(&(message_id.to_owned(), source.clone())) {
                        Some(image) => img(ImageSource::Image(image.clone()))
                            .max_w(px(640.0))
                            .object_fit(ObjectFit::ScaleDown)
                            .into_any_element(),
                        None => {
                            let label = if old_result.trim().is_empty() {
                                format!("[Bild: {}]", short(source))
                            } else {
                                format!("[Bild: {old_result}]")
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

    /// Ein Absatz mit fett, kursiv und Verweisen. GPUI zeichnet ihn als
    /// EINEN Text mit Hervorhebungen über Bereiche — das hält Zeilenumbruch
    /// und Auswahl über die Abschnittsgrenzen hinweg richtig.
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

    /// Rechts, wenn nichts geöffnet ist.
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
                    .child("Kein Gespräch ausgewählt"),
            )
            .when_some(self.hint.clone(), |column, hint| {
                column.child(div().max_w(px(480.0)).text_sm().child(hint))
            })
    }
}

/// Ein Absatz als ein Text: der Text selbst, seine Hervorhebungen und die
/// Bereiche, die auf etwas verweisen.
type Composed = (
    String,
    Vec<(Range<usize>, HighlightStyle)>,
    Vec<(Range<usize>, String)>,
);

/// Fügt die Abschnitte eines Absatzes zu einem Text zusammen und merkt sich,
/// welcher Bereich wie hervorgehoben ist und wohin er verweist.
///
/// Die Bereiche zählen in BYTES, nicht in Zeichen — so rechnet GPUI. Mit
/// Umlauten im Text liegt eine Zählung in Zeichen sonst mitten in einem
/// Zeichen, und der Text lässt sich nicht mehr zeichnen.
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

/// Alle Bildquellen einer HTML-Nachricht.
/// Ein fremdes Bild, das sich aus dem Netz holen liesse. Nur das zählt als
/// „externes Bild nicht geladen": Outlook mobil schickt etwa
/// `blob:outlook-mobile-compose:///…` — ein Verweis in den Speicher des
/// Telefons, das die Mail geschrieben hat. Den lädt kein Programm, und
/// „Bilder laden" würde etwas versprechen, das nicht kommt (#11546).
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

/// Eine Kachel aus der Originalansicht als Bild für GPUI. GPUI will BGRA,
/// vello liefert RGBA — also die Kanäle tauschen. Die Pixel sind deckend,
/// vormultipliziert oder nicht macht damit keinen Unterschied.
fn tile_image(tile: &mail_html::Tile) -> Arc<RenderImage> {
    let mut bgra = tile.rgba.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(tile.width, tile.height, bgra)
        .unwrap_or_else(|| image::RgbaImage::new(tile.width.max(1), tile.height.max(1)));
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// Die Bilder einer alten Darstellung aus dem Grafikspeicher nehmen. GPUI
/// hält jedes `RenderImage` im Atlas, bis man es ausdrücklich freigibt —
/// sonst wächst er bei jedem Ziehen am Fenster um eine ganze Mail.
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

/// Text in Gruppen zerlegen: zusammenhängende zitierte Zeilen („> …") und
/// alles dazwischen. Leere Zeilen am Rand einer Gruppe fallen weg.
fn line_groups(text: &str) -> Vec<(bool, Vec<&str>)> {
    let mut groups: Vec<(bool, Vec<&str>)> = Vec::new();
    for row in text.trim_end().lines() {
        let quote = row.trim_start().starts_with('>');
        match groups.last_mut() {
            Some((kind, rows)) if *kind == quote => rows.push(row),
            // Eine leere Zeile mitten im Zitat beendet es nicht.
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

/// Adressen in einem Text als Verweise markieren.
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
        // Satzzeichen am Ende gehören zum Satz, nicht zur Adresse.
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

/// Zieht ein offenes Gespräch auf den Stand des Kerns nach und nennt die
/// Nachrichten, die dazukamen.
///
/// Neue kommen ans Ende, auch wenn ihr Datum älter ist: Dazwischen
/// geschoben würden sie den Text, der gerade gelesen wird, verrücken. Beim
/// nächsten Öffnen stehen sie nach Datum. Von vorhandenen ändert sich nur
/// die Flagge — der Körper einer Mail ändert sich nicht.
///
/// Ist von dem, was dasteht, nichts mehr im Ordner (anderswo archiviert
/// oder gelöscht), bleibt es stehen: Niemandem wird der Text weggezogen,
/// den er gerade liest.
/// Welche zugeklappten Nachrichten als „N ältere“ zusammengefasst stehen:
/// in einer Strecke zugeklappter Nachrichten nach der ersten alle bis auf
/// die letzten beiden — und nur, wenn es mindestens zwei sind. Die erste
/// bleibt sichtbar (wie fing es an?), die letzten beiden vor dem Offenen
/// auch (worauf antwortet das?).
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

/// Die gefalteten Fassungen einer HTML-Mail als Dokument (schlichte
/// Ansicht): ohne Verlauf, ohne Verlauf und Signatur.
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
                // Eine neue Nachricht kann belegen, was vorher nicht belegt
                // war; die Faltung rechnet der Kern über das ganze Gespräch.
                old_ones.quote_fold = message.quote_fold;
                old_ones.reply_to_id = message.reply_to_id;
            }
            None => {
                new_items.push(message.id.clone());
                is_open.push(message);
            }
        }
    }
    // Eigene Antworten aus „Gesendet“ kommen oft erst nach, sind aber älter
    // als die letzte Nachricht. Stabil: Gleiche Zeiten behalten ihre Folge.
    is_open.sort_by_key(|message| message.sent_at);
    new_items
}

/// Worauf „Antworten“ sich bezieht: die letzte aufgeklappte Nachricht; sind
/// alle zu, die letzte.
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

/// Derselbe Treffer: dasselbe Gespräch im selben Ordner.
fn same_hit(a: &SearchHit, b: &SearchHit) -> bool {
    a.folder_id == b.folder_id && a.row.thread_id == b.row.thread_id
}

/// Führt eine offene Trefferliste mit einer neuen Suche zusammen: Inhalt
/// aus der neuen, Reihenfolge der schon gezeigten aus der alten. Neue
/// Treffer kommen nach Datum dazu — frische Post also oben.
fn merge_hits(old_result: &[SearchHit], new: Vec<SearchHit>) -> Vec<SearchHit> {
    let (mut known, also): (Vec<_>, Vec<_>) = new
        .into_iter()
        .partition(|hits| old_result.iter().any(|old_hit| same_hit(old_hit, hits)));

    // Das Datum, unter dem ein Treffer dort steht, wo er steht. Kam in sein
    // Gespräch gerade Post, ist sein eigenes jünger als sein Platz.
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

/// Um wie viele Zeilen der Treffer an der Stelle `topmost` gewandert ist.
/// Gibt es ihn nicht mehr, zählt der nächste darunter, der noch da ist.
fn rows_moved(old_result: &[SearchHit], new: &[SearchHit], topmost: usize) -> isize {
    (topmost..old_result.len())
        .find_map(|position| {
            new.iter()
                .position(|hits| same_hit(hits, &old_result[position]))
                // Der nächste rückt an die Stelle des verschwundenen.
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

/// Das volle Datum für den Kopf einer geöffneten Nachricht.
fn timestamp_long(milliseconds: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_millis_opt(milliseconds)
        .single()
        .map(|time| time.format("%d.%m.%Y, %H:%M").to_string())
        .unwrap_or_default()
}

/// Der Download-Ordner aus `user-dirs.dirs`, sonst `~/Downloads`.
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

/// Geöffnete Anhänge. Auf dem Mac unter `~/Library/Caches`, wo das System
/// selbst aufräumen darf.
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

/// Ein Ordnername aus einer Kennung, die Schrägstriche enthält.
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

/// „datei.pdf" — oder „datei (2).pdf", wenn es die schon gibt. Nichts wird
/// überschrieben.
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

/// Systemordner heißen bei jedem Anbieter anders („Sent Items", „Gesendete
/// Objekte", „[Gmail]/Sent Mail"). Die App nennt sie einheitlich; nur
/// eigene Ordner behalten ihren Namen.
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

/// Ein Knopf nur mit Symbol, für Werkzeugleisten. Die Beschriftung steht im
/// Hinweis, der beim Darüberfahren erscheint.
fn tool(id: impl Into<ElementId>, symbol: Symbol, hint: &'static str) -> Button {
    Button::new(id).ghost().small().icon(symbol).tooltip(hint)
}

/// Das Absenderbild: Initialen im Kreis. Die Farbe folgt aus dem Namen, damit
/// derselbe Absender im ganzen Verlauf dieselbe hat und zwei verschiedene
/// sich auf einen Blick unterscheiden.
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
        // Dunkel: tiefer Kreis, helle Schrift. Hell umgekehrt — ein
        // blasser Kreis mit kräftiger Schrift im selben Ton.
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

/// Ein senkrechter Strich zwischen Gruppen einer Werkzeugleiste.
fn separator_line(cx: &App) -> Div {
    div().mx_1().w(px(1.0)).h(px(18.0)).bg(cx.theme().border)
}

/// Textstücke aus der Suche als ein Text mit Hervorhebungen. Die Bereiche
/// rechnet erst die Oberfläche aus — in Bytes, wie GPUI sie will; über die
/// Grenze zum Kern gehen nur Stücke.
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

/// Wie viele Nachrichten ein Gespräch hat, gleich hinter den Namen
/// (#11760) — samt den eigenen Antworten, so viele, wie die Leseansicht
/// zeigt. Bei einer einzelnen steht nichts.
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

/// Der Kreis einer Nachricht im Verlauf. Eigene tragen einen Ring in der
/// Farbe, die in dieser App „eigen oder gewählt“ heisst.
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

/// Der Grund eigener Nachrichten im Verlauf: ein Hauch der Farbe von „Du“.
fn own_reason(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme
        .primary
        .opacity(if theme.is_dark() { 0.07 } else { 0.045 })
}

/// „Du“ an eigenen Nachrichten — in der Farbe, die in dieser App „eigen
/// oder gewählt“ heisst.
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
        .child("Du")
}

/// „↩ auf Jana Albrecht“: wo ein Seitenstrang ansetzt.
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

/// Lange Adressen kürzen, damit eine Zeile eine Zeile bleibt.
fn short(text: &str) -> String {
    if text.chars().count() <= 48 {
        return text.to_owned();
    }
    let begin: String = text.chars().take(45).collect();
    format!("{begin}…")
}

/// Bytes so schreiben, wie ein Mensch sie liest.
fn size_readable(bytes: u64) -> String {
    match bytes {
        0..=999 => format!("{bytes} B"),
        1_000..=999_999 => format!("{:.1} kB", bytes as f64 / 1_000.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// Unix-Millisekunden als lokale Zeit. Heute nur die Uhrzeit, in diesem Jahr
/// Tag und Monat, davor das ganze Datum — so hält eine dichte Liste mehr
/// Zeilen, ohne Information zu verlieren.
fn timestamp(milliseconds: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};

    let Some(time) = Local.timestamp_millis_opt(milliseconds).single() else {
        return String::new();
    };
    let today = Local::now();

    if time.date_naive() == today.date_naive() {
        time.format("%H:%M").to_string()
    } else if time.year() == today.year() {
        time.format("%d.%m. %H:%M").to_string()
    } else {
        time.format("%d.%m.%Y").to_string()
    }
}

/// Ein Listenpunkt der schlichten Ansicht: Zeichen, daneben der Text.
///
/// `min_w_0` ist der Punkt: Ohne es wird ein Kind einer Flex-Zeile nie
/// schmaler als sein Text in EINER Zeile, und der läuft rechts hinaus.
fn list_row(chars: String, level: f32, text: impl IntoElement) -> Div {
    h_flex()
        .items_start()
        .gap_1p5()
        .ml(px(12.0 * level))
        .child(div().flex_shrink_0().child(chars))
        .child(div().flex_1().min_w_0().child(text))
}

/// Bis zu so vielen Zeichen behält eine Tabellenzelle ihre eigene Breite.
const SHORT_CELL: usize = 24;

/// Eine Tabellenzeile der schlichten Ansicht. Kurze Zellen („40 €“) bleiben,
/// wie breit sie sind; lange teilen sich den Rest und brechen darin um. Passt
/// auch das nicht nebeneinander, rutschen Zellen in die nächste Zeile.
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

/// Der Auftrag an den Zeichner für die Originalansicht einer Mail.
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
        // Abstand zur Kante der Spalte wie im Webmailer (#11580).
        margin: mail_html::MARGIN,
        // Die Wahl aus den Einstellungen (#11585).
        default_font: mail_font.clone(),
    }
}

/// Wo die lokale Datenbank liegt. Auf dem Desktop darf sich das die App
/// aussuchen; auf Mobile weist die Plattform das Verzeichnis zu, weshalb der
/// Kern es als Parameter nimmt und nie selbst bestimmt.
///
/// Auf dem Mac gehört das nach `~/Library/Application Support` — dort sucht
/// Time Machine, und dort räumt ein Nutzer auf, der eine App entfernt. Ein
/// gesetztes `XDG_DATA_HOME` gilt auch dort, damit Prüfläufe ihr eigenes
/// Verzeichnis bekommen.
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

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` bringt ein eigenes `test`-Makro mit (für Prüfungen im
    // Fenster). Über `super::*` überdeckt es hier das gewöhnliche `#[test]`,
    // und der Bau scheitert an einer Rekursionsgrenze statt an einer
    // verständlichen Meldung.
    use core::prelude::v1::test;

    /// Jede Taste lässt sich binden. `KeyBinding::new` bricht bei einem
    /// Kürzel ab, das GPUI nicht kennt — sonst erst beim Start der App, auf
    /// dem Mac erst dort (`secondary-f`, 18.12.2026).
    #[test]
    fn every_key_can_be_bound() {
        assert_eq!(mailbox_keys().len(), 6);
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

    /// Outlook mobil schickt seine Signatur als `blob:`-Verweis (#11546).
    /// Der ist kein „externes Bild", das sich nach Zustimmung laden liesse.
    #[test]
    fn only_http_images_count_as_loadable_from_the_network() {
        for source in ["https://x.de/a.png", "HTTP://x.de/a.png", " http://x.de/a"] {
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

    /// Die Schriftwahl aus den Einstellungen geht mit jedem Auftrag an den
    /// Zeichner (#11585).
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
        // Erster Start: nichts gespeichert.
        assert_eq!(ColorMode::read_from(&file), ColorMode::System);
        for (mode, _) in ColorMode::ALL {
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
                address: "a@beispiel.de".into(),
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
        // 1 zu · 2 3 4 5 gebündelt · 6 7 zu · 8 offen
        assert_eq!(bundle(&thread_with(8), &is_open(&["8"])), Some(1..5));
    }

    /// Gegenprobe: Zwei oder drei Zugeklappte sind schneller gelesen als
    /// ein Bündel aufgemacht.
    #[test]
    fn short_stretches_stay_single() {
        assert_eq!(bundle(&thread_with(4), &is_open(&["4"])), None);
        assert_eq!(bundle(&thread_with(5), &is_open(&["5"])), None);
        assert_eq!(bundle(&thread_with(6), &is_open(&["6"])), Some(1..3));
    }

    /// Eine offene (ungelesene) Nachricht in der Mitte teilt die Strecke:
    /// Sie bleibt sichtbar, gebündelt wird nur davor.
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

    /// Die Faltung rechnet der Kern über das ganze Gespräch; kommt eine
    /// Nachricht dazu, kann sich die einer alten ändern.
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
        // Der Kern sortiert nach Datum: „2“ trägt ein älteres als „3“.
        let new_items = catch_up_messages(
            &mut is_open,
            vec![message("1", false), message("2", true), message("3", false)],
        );
        assert_eq!(new_items, ["2"]);
        assert_eq!(ids(&is_open), ["1", "3", "2"]);
        assert!(is_open[2].unread);
        assert!(!is_open[0].unread && !is_open[1].unread);

        // Ein zweites Mal dasselbe: nichts Neues, nichts verrückt.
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

        // Das ganze Gespräch ist weg: Der Text unter dem Blick bleibt.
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
        // „c“ bekam eine Antwort und stünde jetzt vorn, „neu“ ist frisch,
        // „alt“ wurde nachträglich gefunden, „b“ ist gelöscht.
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
        assert_eq!(list[3].row.last_message_at, 60, "Inhalt ist der neue");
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
        // Der oberste selbst ist weg: „c“ rückt an seine Stelle.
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

    /// GPUI rechnet Bereiche in Bytes. Mit Umlauten vor einer Hervorhebung
    /// liegt eine Zählung in Zeichen mitten in einem Zeichen — dann zeichnet
    /// der Text nicht, oder die Hervorhebung sitzt verschoben.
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
        assert_eq!(highlights.len(), 2, "fett und Verweis, sonst nichts");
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

    /// Legt ein Konto gegen den lokalen GreenMail-Container an — im ECHTEN
    /// Datenverzeichnis und im ECHTEN Schlüsselbund, damit die App beim
    /// nächsten Start etwas zu zeigen hat.
    ///
    /// Das ist kein Prüfpunkt, sondern ein Werkzeug: Ein Fenster lässt sich
    /// von hier aus nicht anklicken, und ein Konto, das schon da ist, macht
    /// den Weg ohne Klick sichtbar.
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support \
    ///     -- --ignored demo_konto --nocapture
    /// ```
    fn form(protocol: MailProtocol) -> Form {
        Form {
            protocol,
            tls_mode: TlsMode::Tls,
            label: String::new(),
            sender_name: "  ".into(),
            address: " post@beispiel.de ".into(),
            host: "mail.beispiel.de".into(),
            port: String::new(),
            username: String::new(),
            password: "geheim".into(),
            smtp_host: "smtp.beispiel.de".into(),
            smtp_port: "465".into(),
            jmap_session: String::new(),
        }
    }

    #[test]
    fn starttls_applies_on_an_own_port_too_but_never_for_jmap() {
        let mut imap = form(MailProtocol::Imap);
        imap.tls_mode = TlsMode::Starttls;
        imap.port = "3143".into();
        let draft = imap.to_draft(AuthMethod::Password).expect("Entwurf");
        assert_eq!(draft.connection.tls_mode, TlsMode::Starttls);
        assert_eq!(draft.connection.port, 3143);

        let mut jmap = form(MailProtocol::Jmap);
        jmap.tls_mode = TlsMode::Starttls;
        let draft = jmap.to_draft(AuthMethod::Password).expect("Entwurf");
        assert_eq!(draft.connection.tls_mode, TlsMode::Tls);
    }

    #[test]
    fn jmap_accounts_carry_no_smtp_values_and_take_443() {
        let draft = form(MailProtocol::Jmap)
            .to_draft(AuthMethod::Password)
            .expect("Entwurf");
        assert_eq!(draft.connection.port, 443);
        assert_eq!(draft.connection.smtp_host, None);
        assert_eq!(draft.connection.smtp_port, None);
        assert_eq!(draft.sender_name, None, "ein leerer Name ist keiner");
        assert_eq!(draft.connection.username, "post@beispiel.de");
    }

    #[test]
    fn imap_accounts_keep_smtp_and_take_993() {
        let draft = form(MailProtocol::Imap)
            .to_draft(AuthMethod::Password)
            .expect("Entwurf");
        assert_eq!(draft.connection.port, 993);
        assert_eq!(
            draft.connection.smtp_host.as_deref(),
            Some("smtp.beispiel.de")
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
        let sections = find_links("Siehe https://beispiel.de/a?b=1. Oder mailto:x@y.de, danke");
        let links: Vec<&str> = sections
            .iter()
            .filter_map(|section| section.link.as_deref())
            .collect();
        assert_eq!(links, ["https://beispiel.de/a?b=1", "mailto:x@y.de"]);
        let whole: String = sections
            .iter()
            .map(|section| section.text.as_str())
            .collect();
        assert_eq!(
            whole,
            "Siehe https://beispiel.de/a?b=1. Oder mailto:x@y.de, danke"
        );
    }

    #[test]
    fn saving_overwrites_nothing() {
        let folder = std::env::temp_dir().join(format!("rustymail-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("ordner");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a.pdf"));
        std::fs::write(folder.join("a.pdf"), b"x").expect("schreiben");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a (2).pdf"));
        std::fs::write(folder.join("a (2).pdf"), b"x").expect("schreiben");
        assert_eq!(free_name(&folder, "a.pdf"), folder.join("a (3).pdf"));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    #[ignore = "legt ein echtes Konto an — nur von Hand"]
    fn create_demo_account_against_greenmail() {
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");

        runtime.block_on(async {
            // Vorhandene zuerst weg, sonst sammeln sich bei jedem Lauf neue.
            for account in core.accounts().await.expect("lesen") {
                core.remove_account(account.id).await.expect("entfernen");
            }

            // Jede Biene hat ihren eigenen GreenMail-Benutzer; ohne Angabe
            // der gemeinsame `test`.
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
                .expect("anlegen");

            println!("Konto {id} angelegt");
        });
    }

    /// Geht die Kette der Oberfläche gegen das ECHTE Datenverzeichnis durch:
    /// Konten → Ordner → Abgleich → Gespräche → Gespräch öffnen.
    ///
    /// Ein Fenster lässt sich von hier aus nicht verlässlich anklicken (der
    /// Zeiger rechnet in einem anderen Koordinatenraum als der Compositor).
    /// Dieser Test ersetzt den Klick, nicht die Augen: Er prüft, ob der Kern
    /// mit DIESER Datenbank dieselben Antworten gibt wie im Testverzeichnis.
    #[test]
    #[ignore = "braucht Container und angelegtes Demo-Konto"]
    fn the_ui_chain_against_the_real_directory() {
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");

        runtime.block_on(async {
            let accounts = core.accounts().await.expect("Konten");
            assert_eq!(accounts.len(), 1, "erst `demo_konto…` laufen lassen");

            let folder = core.folders(accounts[0].id.clone()).await.expect("Ordner");
            let inbox = folder
                .iter()
                .find(|o| o.role == FolderRole::Inbox)
                .expect("Eingang");
            println!("Ordnerkennung: {}", inbox.id);

            core.sync(inbox.id.clone()).await.expect("Abgleich");

            let page = core
                .threads(inbox.id.clone(), None, 100)
                .await
                .expect("Gespräche");
            println!("Gespräche: {}", page.rows.len());
            for row in &page.rows {
                println!("  thread_id={:?} betreff={:?}", row.thread_id, row.subject);
            }

            let strand = page.rows.first().expect("mindestens ein Gespräch");
            let messages = core
                .thread(inbox.id.clone(), strand.thread_id.clone())
                .await
                .expect("Gespräch");
            println!("Nachrichten im ersten Gespräch: {}", messages.len());

            assert!(
                !messages.is_empty(),
                "Das Gespräch {:?} im Ordner {:?} liefert nichts",
                strand.thread_id,
                inbox.id
            );
        });
    }

    /// Prüft den ECHTEN Tresor des Betriebssystems, nicht eine Nachbildung.
    ///
    /// `#[ignore]`, weil dafür ein Schlüsselbund-Dienst laufen muss — auf
    /// einem Bau-Server ohne Sitzung gibt es keinen, und ein Test, der dort
    /// rot ist, wird irgendwann abgeschaltet statt gelesen. Von Hand:
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "braucht einen laufenden Schlüsselbund-Dienst"]
    fn the_real_keyring_writes_reads_and_deletes() {
        let keyring_store = SystemKeyring;
        let id = "probe:rustymail:test".to_owned();

        // Vorher sauber, auch wenn ein voriger Lauf abgebrochen ist.
        keyring_store.delete(id.clone()).expect("vorher aufräumen");
        assert_eq!(keyring_store.read(id.clone()).expect("lesen"), None);

        keyring_store
            .write(id.clone(), "geheim".to_owned())
            .expect("schreiben");
        assert_eq!(
            keyring_store.read(id.clone()).expect("lesen"),
            Some("geheim".to_owned())
        );

        keyring_store.delete(id.clone()).expect("löschen");
        assert_eq!(
            keyring_store.read(id).expect("lesen"),
            None,
            "Der Eintrag ist nach dem Löschen noch da"
        );
    }
}
