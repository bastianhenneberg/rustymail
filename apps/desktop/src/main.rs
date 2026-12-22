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
macro_rules! strg {
    ($t:literal) => {
        concat!("ctrl-", $t)
    };
}
#[cfg(target_os = "macos")]
macro_rules! strg {
    ($t:literal) => {
        concat!("cmd-", $t)
    };
}

/// Dasselbe Kürzel, wie es im Hinweis steht: „Strg+B“ unter Linux und
/// Windows, „⌘B“ auf dem Mac.
#[cfg(not(target_os = "macos"))]
macro_rules! taste {
    (umschalt $t:literal) => {
        concat!("Strg+Umschalt+", $t)
    };
    ($t:literal) => {
        concat!("Strg+", $t)
    };
}
#[cfg(target_os = "macos")]
macro_rules! taste {
    (umschalt $t:literal) => {
        concat!("⇧⌘", $t)
    };
    ($t:literal) => {
        concat!("⌘", $t)
    };
}

mod absenderbild;
mod benachrichtigung;
mod bilderfreigabe;
mod blaettern;
mod browseranmeldung;
mod editor;
mod entwuerfe;
mod farbschema;
mod klappen;
mod konto_einrichten;
mod konto_passwort;
mod lesetext;
mod listenwahl;
mod mailschrift;
mod markieren;
mod nanohive_einrichten;
mod nanohive_trennen;
mod signatur;
mod tresor;
mod verweis;
mod vorschlaege;
mod ziehen;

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
use gpui_kit::component::select::{Select, SelectEvent};
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Selectable, Sizable, Theme, ThemeMode, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use farbschema::Farbschema;
use mail_core::dokument::{Abschnitt, Block, Dokument};
use mail_core::{
    Adresse, Anbieter, AnhangAnsicht, Anmeldeart, Datei, Einrichtung, Entwurfsinhalt, Ereignis,
    EreignisHoerer, Gesundheit, Kern, KontoAnsicht, Kontoaenderung, Kontoeinstellungen,
    Kontoentwurf, NachrichtAnsicht, OrdnerAnsicht, Ordnerrolle, Protokoll, Schreibart,
    Schreibvorlage, Suchergebnis, Suchtreffer, Textstueck, ThreadZeile, Tresor, Verbindungsdaten,
    Verschluesselung,
};

const DIENST: &str = "rustymail";

/// Höhe der Kopfleisten über Liste und Lesebereich. Gleich hoch, damit
/// ihre Unterkanten eine Linie bilden.
const KOPFHOEHE: f32 = 52.0;

/// Höhe einer Zeile der Gesprächsliste; alle sind gleich hoch.
const ZEILENHOEHE: f32 = 60.0;
/// Platz unter einer waagerecht rollenden Mail für ihre Rollleiste, damit
/// die Leiste nicht über der letzten Zeile liegt.
const ROLLLEISTE: f32 = 12.0;

/// Wie viele der neuesten Mails eines Ordners nach dem Abgleich schon ihren
/// Text bekommen. Genug für das, was man nach dem Öffnen eines Ordners
/// anklickt; nicht so viel, dass ein grosser Ordner minutenlang lädt.
const VORLADEN: u32 = 25;

/// So viele Treffer zeigt die Suche. Wer mehr braucht, tippt ein Wort mehr.
const SUCHTREFFER: u32 = 100;

/// So viele Nachrichten trägt ein Durchgang des Suchindex-Nachbaus ein.
/// Klein genug, dass die Datenbank zwischendurch frei ist; jeder Durchgang
/// ist für sich festgeschrieben.
const NACHBAU_STAPEL: u32 = 200;

actions!(rustymail, [SucheOeffnen, Rueckgaengig]);

/// Größe des Absenderbilds im Lesebereich.
const AVATAR: f32 = 36.0;

// Symbole, die gpui-kit nicht von sich aus mitbringt. Ausgewählt, nicht
// der ganze Katalog: Jedes Symbol landet im Binary.
gpui_kit::assets::icon_assets!(
    MailSymbole,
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
        Lightbulb
    ]
);

/// Erst die eigenen Symbole, dann alles, was gpui-kit selbst braucht.
struct Bestand;

impl AssetSource for Bestand {
    fn load(&self, pfad: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(inhalt) = MailSymbole.load(pfad)? {
            return Ok(Some(inhalt));
        }
        match editor::Symbole.load(pfad)? {
            Some(inhalt) => Ok(Some(inhalt)),
            None => gpui_kit::assets::Assets.load(pfad),
        }
    }

    fn list(&self, pfad: &str) -> Result<Vec<SharedString>> {
        let mut alle = MailSymbole.list(pfad)?;
        alle.extend(editor::Symbole.list(pfad)?);
        alle.extend(gpui_kit::assets::Assets.list(pfad)?);
        Ok(alle)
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
            .with(tracing_subscriber::filter::filter_fn(|meldung| {
                mail_core::protokoll_erlaubt(meldung.target(), *meldung.level())
            }))
            .with(tracing_subscriber::fmt::layer())
            .init();
    }

    // Der Kern ist tokio-Code: async-imap, reqwest und die Zeitgeber
    // erwarten eine tokio-Laufzeit. GPUI hat einen eigenen Ausführer und
    // kennt tokio nicht. Also läuft der Kern auf einer eigenen Laufzeit im
    // Hintergrund, und die Oberfläche wartet nur auf das Ergebnis — ein
    // `JoinHandle` lässt sich in jedem Ausführer abwarten.
    let laufzeit = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("rustymail-kern")
        .build()
    {
        Ok(laufzeit) => laufzeit,
        Err(fehler) => {
            eprintln!("Keine tokio-Laufzeit: {fehler}");
            std::process::exit(1);
        }
    };
    // Die Unterbefehle: brauchen kein Fenster, also entscheiden sie sich vor
    // GPUI.
    let mut argumente = std::env::args_os().skip(1);
    let befehl = argumente.next();
    if befehl.as_deref() == Some(konto_einrichten::BEFEHL.as_ref()) {
        return konto_einrichten::ausfuehren(argumente, &laufzeit);
    }
    if befehl.as_deref() == Some(konto_passwort::BEFEHL.as_ref()) {
        return konto_passwort::ausfuehren(argumente, &laufzeit);
    }
    if befehl.as_deref() == Some(nanohive_einrichten::BEFEHL.as_ref()) {
        return nanohive_einrichten::ausfuehren(argumente, &laufzeit);
    }
    if befehl.as_deref() == Some(nanohive_trennen::BEFEHL.as_ref()) {
        return nanohive_trennen::ausfuehren(argumente);
    }

    let griff = laufzeit.handle().clone();
    // `Kern::neu` läuft im Hauptfaden; was es an tokio-Teilen anlegt, soll
    // die Laufzeit oben finden.
    let _drin = laufzeit.enter();

    gpui_kit::application().with_assets(Bestand).run(move |cx| {
        gpui_kit::init(cx);
        // Wie die App sich in Systembenachrichtigungen nennt. Vor dem
        // ersten Fenster und der ersten Meldung (siehe GPUI).
        cx.set_app_identity("rustymail", "RustyMail");
        // „/“ nur, wo nicht getippt wird — sonst stünde in keiner Mail mehr
        // ein Schrägstrich. Esc ausserhalb eines Feldes schliesst die Suche
        // ebenso wie im Suchfeld (dort reicht das Feld es nach oben durch).
        cx.bind_keys(postfach_tasten());
        editor::tasten_binden(cx);
        #[cfg(target_os = "macos")]
        mac_menue(cx);
        // Vor dem ersten Fenster: Die Wahl gilt ab dem ersten Bild, nicht
        // erst nach einem Aufblitzen in der falschen Farbe. „Wie das
        // System“ fragt hier die Plattform; sobald das Fenster steht,
        // übernimmt dessen eigenes Erscheinungsbild (`Postfach::neu`).
        let modus = Farbmodus::gespeichert();
        let schema = Farbschema::lesen_aus(&Farbschema::datei(&datenverzeichnis()));
        schema.anwenden(modus.aufgeloest(cx.window_appearance()), cx);
        #[cfg(target_os = "linux")]
        schrift_mit_fettschnitt_waehlen(cx);

        let optionen = WindowOptions {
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

        gpui_kit::open_window(optionen, cx, move |window, cx| {
            cx.new(|cx| Postfach::neu(griff, window, cx))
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
/// neben ihr ([`Farbmodus::datei`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Farbmodus {
    Hell,
    Dunkel,
    /// Folgt dem Erscheinungsbild des Systems, auch wenn es sich ändert.
    /// Vorgabe: Wer nichts gewählt hat, bekommt, was sein System zeigt.
    #[default]
    System,
}

impl Farbmodus {
    const ALLE: [(Farbmodus, &'static str); 3] = [
        (Farbmodus::Hell, "Hell"),
        (Farbmodus::Dunkel, "Dunkel"),
        (Farbmodus::System, "Wie das System"),
    ];

    fn wort(self) -> &'static str {
        match self {
            Farbmodus::Hell => "hell",
            Farbmodus::Dunkel => "dunkel",
            Farbmodus::System => "system",
        }
    }

    /// Unbekanntes oder Kaputtes ist „Wie das System“ — eine Datei, die
    /// jemand von Hand bearbeitet hat, soll die App nicht aufhalten.
    fn aus_wort(wort: &str) -> Self {
        match wort.trim() {
            "hell" => Farbmodus::Hell,
            "dunkel" => Farbmodus::Dunkel,
            _ => Farbmodus::System,
        }
    }

    fn datei() -> PathBuf {
        Path::new(&datenverzeichnis()).join("darstellung")
    }

    fn gespeichert() -> Self {
        Self::lesen_aus(&Self::datei())
    }

    fn speichern(self) -> std::io::Result<()> {
        self.speichern_in(&Self::datei())
    }

    /// Keine Datei (erster Start) heisst: „Wie das System“.
    fn lesen_aus(ziel: &Path) -> Self {
        std::fs::read_to_string(ziel)
            .map(|inhalt| Self::aus_wort(&inhalt))
            .unwrap_or_default()
    }

    /// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt
    /// die alte Wahl stehen statt einer halben.
    fn speichern_in(self, ziel: &Path) -> std::io::Result<()> {
        if let Some(ordner) = ziel.parent() {
            std::fs::create_dir_all(ordner)?;
        }
        let zwischen = ziel.with_extension("neu");
        std::fs::write(&zwischen, format!("{}\n", self.wort()))?;
        std::fs::rename(zwischen, ziel)
    }

    /// Hell oder dunkel, für dieses Erscheinungsbild des Systems.
    fn aufgeloest(self, system: WindowAppearance) -> ThemeMode {
        match self {
            Farbmodus::Hell => ThemeMode::Light,
            Farbmodus::Dunkel => ThemeMode::Dark,
            Farbmodus::System => system.into(),
        }
    }
}

/// Das Farbschema „Standard“: die Farben eines Mail-Programms statt der
/// Vorgabe von gpui-kit. Angewandt von [`Farbschema::anwenden`].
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
fn farben_setzen(modus: ThemeMode, cx: &mut App) {
    let farbe = |rgb: u32| -> Hsla { gpui_kit::rgb(rgb).into() };
    // Über `update`, nicht `global_mut`: Nur so zieht gpui-kit die
    // Farbmarken nach, aus denen die Knöpfe gezeichnet werden.
    match modus {
        ThemeMode::Dark => Theme::update(cx, |theme| {
            let blau = farbe(0x3b82f6);
            theme.background = farbe(0x1b1c1f);
            theme.foreground = farbe(0xe6e7ea);
            theme.sidebar = farbe(0x141517);
            theme.sidebar_foreground = farbe(0xd4d6db);
            theme.sidebar_border = farbe(0x26282c);
            theme.border = farbe(0x2a2c31);
            theme.muted = farbe(0x24262a);
            theme.muted_foreground = farbe(0x959aa4);
            theme.list_hover = farbe(0x222429);
            theme.list_active = farbe(0x1f3354);
            theme.list_active_border = blau;
            theme.secondary = farbe(0x25272c);
            theme.secondary_hover = farbe(0x2d3035);
            theme.secondary_active = farbe(0x33363c);
            theme.primary = blau;
            theme.primary_hover = farbe(0x4f8ff7);
            theme.primary_active = farbe(0x2f6fdc);
            theme.primary_foreground = farbe(0xffffff);
            theme.button_primary = blau;
            theme.button_primary_hover = farbe(0x4f8ff7);
            theme.button_primary_active = farbe(0x2f6fdc);
            theme.button_primary_foreground = farbe(0xffffff);
            theme.link = farbe(0x6ea4ff);
            theme.link_hover = farbe(0x8cb8ff);
            theme.ring = blau;
        }),
        ThemeMode::Light => Theme::update(cx, |theme| {
            let blau = farbe(0x2563eb);
            theme.background = farbe(0xffffff);
            theme.foreground = farbe(0x1d1f23);
            theme.sidebar = farbe(0xeef0f3);
            theme.sidebar_foreground = farbe(0x2b2e34);
            theme.sidebar_border = farbe(0xdcdfe4);
            theme.border = farbe(0xe2e4e8);
            theme.muted = farbe(0xf1f2f4);
            theme.muted_foreground = farbe(0x5c626c);
            theme.list_hover = farbe(0xe9ebef);
            theme.list_active = farbe(0xdde8fc);
            theme.list_active_border = blau;
            theme.secondary = farbe(0xf1f2f4);
            theme.secondary_hover = farbe(0xe7e9ec);
            theme.secondary_active = farbe(0xdee1e5);
            theme.primary = blau;
            theme.primary_hover = farbe(0x1d4ed8);
            theme.primary_active = farbe(0x1e40af);
            theme.primary_foreground = farbe(0xffffff);
            theme.button_primary = blau;
            theme.button_primary_hover = farbe(0x1d4ed8);
            theme.button_primary_active = farbe(0x1e40af);
            theme.button_primary_foreground = farbe(0xffffff);
            theme.link = farbe(0x1d5fd6);
            theme.link_hover = farbe(0x1e40af);
            theme.ring = blau;
            // „Konto entfernen“: Die Vorgabe (Rot-600 auf Rosa) liegt unter
            // 4,5:1. Eine Stufe tiefer liest es sich, ohne lauter zu werden.
            theme.button_danger_foreground = farbe(0xb91c1c);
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
fn schrift_mit_fettschnitt_waehlen(cx: &mut App) {
    const MIT_FETTSCHNITT: [&str; 3] = ["Noto Sans", "Liberation Sans", "DejaVu Sans"];

    let vorhanden = cx.text_system().all_font_names();
    match MIT_FETTSCHNITT
        .iter()
        .find(|familie| vorhanden.iter().any(|name| name == *familie))
    {
        Some(familie) => {
            tracing::info!(%familie, "Oberflächenschrift mit Fett-Schnitt");
            Theme::global_mut(cx).font_family = (*familie).into();
        }
        None => tracing::warn!(
            "keine Schrift mit eigenem Fett-Schnitt gefunden — Fettdruck kann fehlen"
        ),
    }
}

/// Die Tasten des Postfachs. Als Liste ohne `App`, damit ein Test jede
/// Bindung einmal erzeugt (siehe `editor::tasten`).
fn postfach_tasten() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(strg!("f"), SucheOeffnen, Some("Postfach")),
        KeyBinding::new(
            "/",
            SucheOeffnen,
            Some("Postfach && !Input && !Schreibfeld"),
        ),
        KeyBinding::new("escape", Escape, Some("Postfach && !Input && !Schreibfeld")),
        // In einem Eingabefeld nimmt Strg+Z den Text zurück, sonst den
        // letzten Umzug.
        KeyBinding::new(
            strg!("z"),
            Rueckgaengig,
            Some("Postfach && !Input && !Schreibfeld"),
        ),
    ]
}

#[cfg(target_os = "macos")]
actions!(rustymail, [Beenden]);

/// Auf dem Mac gehört zu jeder App ein Menü in der Leiste oben und ⌘Q zum
/// Beenden. Schliesst man dort das letzte Fenster, läuft eine App sonst
/// weiter, ohne dass etwas von ihr zu sehen ist — hier gibt es nur das eine
/// Fenster, also endet sie mit ihm. Unter Linux und Windows endet GPUI von
/// selbst mit dem letzten Fenster.
#[cfg(target_os = "macos")]
fn mac_menue(cx: &mut App) {
    cx.on_action(|_: &Beenden, cx| cx.quit());
    cx.bind_keys([KeyBinding::new("cmd-q", Beenden, None)]);
    cx.set_menus([Menu {
        name: "RustyMail".into(),
        items: vec![MenuItem::action("RustyMail beenden", Beenden)],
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
/// anhand des Betriebssystems. Auf Windows gilt die Umsetzung in `tresor.rs`:
/// Dort passt ein langes Token nicht in einen Eintrag (Bug #1841).
struct Schluesselbund;

#[cfg(not(windows))]
impl Tresor for Schluesselbund {
    fn lies(&self, kennung: String) -> mail_core::Ergebnis<Option<String>> {
        match eintrag(&kennung)?.get_password() {
            Ok(geheimnis) => Ok(Some(geheimnis)),
            // „Nicht da" ist kein Fehler: Beim ersten Start ist nichts da.
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(fehler) => Err(mail_core::Fehler::Speicher {
                grund: format!("Tresor nicht lesbar: {fehler}"),
            }),
        }
    }

    fn schreib(&self, kennung: String, geheimnis: String) -> mail_core::Ergebnis<()> {
        eintrag(&kennung)?
            .set_password(&geheimnis)
            .map_err(|fehler| mail_core::Fehler::Speicher {
                grund: format!("Tresor nicht beschreibbar: {fehler}"),
            })
    }

    fn loesche(&self, kennung: String) -> mail_core::Ergebnis<()> {
        match eintrag(&kennung)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(fehler) => Err(mail_core::Fehler::Speicher {
                grund: format!("Tresoreintrag nicht löschbar: {fehler}"),
            }),
        }
    }
}

#[cfg(not(windows))]
fn eintrag(kennung: &str) -> mail_core::Ergebnis<keyring::Entry> {
    keyring::Entry::new(DIENST, kennung).map_err(|fehler| mail_core::Fehler::Speicher {
        grund: format!("kein Tresor erreichbar: {fehler}"),
    })
}

/// Ereignisse aus dem Kern. Der Rückruf kommt aus einem fremden Thread, und
/// GPUI will Änderungen am Zustand im eigenen Faden — also ein Kanal, den
/// eine Aufgabe der Oberfläche ausliest (`Postfach::kern_meldet`), statt
/// eines Zugriffs auf den Zustand von aussen.
struct Kanalhoerer(tokio::sync::mpsc::UnboundedSender<Ereignis>);

impl EreignisHoerer for Kanalhoerer {
    fn hoere(&self, ereignis: Ereignis) {
        tracing::debug!(?ereignis, "Kern meldet");
        // Ist das Fenster zu, hört niemand mehr zu — kein Fehler.
        let _ = self.0.send(ereignis);
    }
}

/// Die Eingabefelder eines Kontos — zum Anlegen wie zum Bearbeiten. Jedes
/// ist ein eigener Zustand in GPUI (Schreibmarke, Auswahl, Rückgängig);
/// gelesen wird erst beim Speichern.
struct Felder {
    beschriftung: Entity<InputState>,
    absendername: Entity<InputState>,
    adresse: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    benutzer: Entity<InputState>,
    passwort: Entity<InputState>,
    smtp_host: Entity<InputState>,
    smtp_port: Entity<InputState>,
    jmap_sitzung: Entity<InputState>,
    /// Mehrzeilig, deshalb ein anderer Feldtyp als die übrigen.
    signatur: Entity<TextareaState>,
}

impl Felder {
    fn neu(window: &mut Window, cx: &mut Context<Postfach>) -> Self {
        let mut feld = |vorgabe: &str, verdeckt: bool| {
            let vorgabe = vorgabe.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(vorgabe)
                    .masked(verdeckt)
            })
        };
        Self {
            beschriftung: feld("", false),
            absendername: feld("", false),
            adresse: feld("", false),
            host: feld("", false),
            port: feld("993", false),
            benutzer: feld("", false),
            // Nicht nur Kosmetik: ein Passwort, das im Klartext im Fenster
            // steht, landet in jedem Screenshot und auf jedem Bildschirm,
            // über den jemand hinwegsieht.
            passwort: feld("", true),
            smtp_host: feld("", false),
            smtp_port: feld("", false),
            jmap_sitzung: feld("", false),
            signatur: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder("Viele Grüße\nVorname Nachname")
            }),
        }
    }

    fn lesen(
        &self,
        protokoll: Protokoll,
        verschluesselung: Verschluesselung,
        cx: &App,
    ) -> Formular {
        let wert = |feld: &Entity<InputState>| feld.read(cx).value().to_string();
        Formular {
            protokoll,
            verschluesselung,
            beschriftung: wert(&self.beschriftung),
            absendername: wert(&self.absendername),
            adresse: wert(&self.adresse),
            host: wert(&self.host),
            port: wert(&self.port),
            benutzer: wert(&self.benutzer),
            passwort: wert(&self.passwort),
            smtp_host: wert(&self.smtp_host),
            smtp_port: wert(&self.smtp_port),
            jmap_sitzung: wert(&self.jmap_sitzung),
        }
    }

    fn setzen(
        &self,
        werte: [(&Entity<InputState>, String); 10],
        window: &mut Window,
        cx: &mut App,
    ) {
        for (feld, wert) in werte {
            feld.update(cx, |feld, cx| feld.set_value(wert, window, cx));
        }
    }

    /// Leer für ein neues Konto. Auch das Passwort: Es aus der Oberfläche zu
    /// nehmen, sobald es im Tresor liegt, heisst, es nicht ohne Grund für die
    /// Laufzeit des Fensters im Speicher zu halten.
    fn leeren(&self, window: &mut Window, cx: &mut App) {
        self.setzen(
            [
                (&self.beschriftung, String::new()),
                (&self.absendername, String::new()),
                (&self.adresse, String::new()),
                (&self.host, String::new()),
                (&self.port, "993".to_owned()),
                (&self.benutzer, String::new()),
                (&self.passwort, String::new()),
                (&self.smtp_host, String::new()),
                (&self.smtp_port, String::new()),
                (&self.jmap_sitzung, String::new()),
            ],
            window,
            cx,
        );
        self.signatur
            .update(cx, |feld, cx| feld.set_value("", window, cx));
    }

    /// Mit dem gespeicherten Stand eines Kontos füllen. Das Passwort bleibt
    /// leer — der Kern gibt es nicht heraus, und leer heisst beim Speichern:
    /// unverändert.
    fn fuellen(&self, konto: &Kontoeinstellungen, window: &mut Window, cx: &mut App) {
        let verbindung = &konto.verbindung;
        self.setzen(
            [
                (&self.beschriftung, konto.beschriftung.clone()),
                (
                    &self.absendername,
                    konto.absendername.clone().unwrap_or_default(),
                ),
                (&self.adresse, konto.adresse.clone()),
                (&self.host, verbindung.host.clone()),
                (&self.port, verbindung.port.to_string()),
                (&self.benutzer, verbindung.benutzer.clone()),
                (&self.passwort, String::new()),
                (
                    &self.smtp_host,
                    verbindung.smtp_host.clone().unwrap_or_default(),
                ),
                (
                    &self.smtp_port,
                    verbindung
                        .smtp_port
                        .map(|port| port.to_string())
                        .unwrap_or_default(),
                ),
                (
                    &self.jmap_sitzung,
                    verbindung.jmap_sitzung.clone().unwrap_or_default(),
                ),
            ],
            window,
            cx,
        );
        let signatur = konto.signatur.clone().unwrap_or_default();
        self.signatur
            .update(cx, |feld, cx| feld.set_value(signatur, window, cx));
    }
}

/// Was im Formular steht, als Text. Getrennt von den Feldern, damit die
/// Prüfung ohne Fenster auskommt.
struct Formular {
    protokoll: Protokoll,
    /// Beim Lesen über IMAP; JMAP ist immer HTTPS.
    verschluesselung: Verschluesselung,
    beschriftung: String,
    absendername: String,
    adresse: String,
    host: String,
    port: String,
    benutzer: String,
    passwort: String,
    smtp_host: String,
    smtp_port: String,
    jmap_sitzung: String,
}

impl Formular {
    /// Der Port, wenn das Feld leer ist: 993 für IMAP, 443 für JMAP.
    fn vorgabeport(protokoll: Protokoll) -> u16 {
        match protokoll {
            Protokoll::Imap => 993,
            Protokoll::Jmap => 443,
        }
    }

    fn zu_entwurf(&self, anmeldeart: Anmeldeart) -> Result<Kontoentwurf, String> {
        let port: u16 = if self.port.trim().is_empty() {
            Self::vorgabeport(self.protokoll)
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

        if self.adresse.trim().is_empty() {
            return Err("Ohne Adresse geht es nicht.".to_owned());
        }
        if self.host.trim().is_empty() {
            return Err("Ohne Server geht es nicht.".to_owned());
        }
        let ohne_leere = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
        let jmap = self.protokoll == Protokoll::Jmap;

        Ok(Kontoentwurf {
            beschriftung: self.beschriftung.trim().to_owned(),
            absendername: ohne_leere(&self.absendername),
            adresse: self.adresse.trim().to_owned(),
            protokoll: self.protokoll,
            verbindung: Verbindungsdaten {
                // Im Formular Passwort, ausser das Konto hatte schon XOAUTH2:
                // Ein Bearbeiten soll die Anmeldung nicht still umstellen.
                anmeldeart,
                // Setzt `einstellungen_entwurf`, wenn das Konto einen hat.
                anbieter: None,
                host: self.host.trim().to_owned(),
                // Der Benutzername ist meistens die Adresse — aber nicht
                // immer, deshalb ein eigenes Feld mit Vorbelegung.
                benutzer: ohne_leere(&self.benutzer)
                    .unwrap_or_else(|| self.adresse.trim().to_owned()),
                port,
                verschluesselung: if jmap {
                    Verschluesselung::Tls
                } else {
                    self.verschluesselung
                },
                // JMAP sendet über HTTP, IMAP-Konten über SMTP — das jeweils
                // andere Feld wird nicht mitgespeichert.
                jmap_sitzung: if jmap {
                    ohne_leere(&self.jmap_sitzung)
                } else {
                    None
                },
                smtp_host: if jmap {
                    None
                } else {
                    ohne_leere(&self.smtp_host)
                },
                smtp_port: if jmap { None } else { smtp_port },
            },
            geheimnis: self.passwort.clone(),
        })
    }
}

/// Die Einstellungsansicht. `konto_id: None` heisst: neues Konto.
struct Einstellungen {
    konto_id: Option<String>,
    protokoll: Protokoll,
    /// TLS oder STARTTLS beim Lesen (IMAP).
    verschluesselung: Verschluesselung,
    anmeldeart: Anmeldeart,
    /// Gesetzt bei einem Konto, das sich im Browser anmeldet. Server und
    /// Passwort zeigt das Formular dann nicht.
    anbieter: Option<Anbieter>,
    browser: Option<browseranmeldung::Browserlauf>,
    browser_hinweis: Option<String>,
    /// Lädt gerade die gespeicherten Werte — dann ist das Formular noch
    /// nicht das des Kontos und darf nicht gespeichert werden.
    laedt: bool,
    laeuft: bool,
    pruefung_laeuft: bool,
    pruefung: Option<Gesundheit>,
    /// Der erste Klick auf „Entfernen" fragt nur nach.
    entfernen_frage: bool,
    hinweis: Option<String>,
}

impl Einstellungen {
    fn neu(konto_id: Option<String>) -> Self {
        Self {
            laedt: konto_id.is_some(),
            konto_id,
            protokoll: Protokoll::Imap,
            verschluesselung: Verschluesselung::Tls,
            anmeldeart: Anmeldeart::Passwort,
            anbieter: None,
            browser: None,
            browser_hinweis: None,
            laeuft: false,
            pruefung_laeuft: false,
            pruefung: None,
            entfernen_frage: false,
            hinweis: None,
        }
    }
}

/// Was nach dem Senden neu gelesen wird: Liste und offenes Gespräch.
type Nachgeladen = Result<(Option<listenwahl::Liste>, Option<Vec<NachrichtAnsicht>>), String>;

/// Die offene Schreibmaske: Antwort, Weiterleitung oder neue Mail.
///
/// Es gibt höchstens eine. Eine zweite Maske neben der ersten wäre ein
/// eigenes Fenster — das kommt, wenn jemand es braucht, nicht vorher.
struct Schreibmaske {
    konto_id: String,
    art: Schreibart,
    bezug: Option<String>,
    an: Entity<InputState>,
    kopie: Entity<InputState>,
    blindkopie: Entity<InputState>,
    betreff: Entity<InputState>,
    /// Der Text: formatiert oder „Nur Text" (#11452).
    text: Entity<editor::Schreibfeld>,
    /// Was mitgeht. Nur zur Anzeige — die Dateien selbst liegen beim Entwurf
    /// im Kern, sobald es ihn gibt. Gelesen werden sie beim Anhängen und
    /// nicht beim Senden: Wer die Datei danach verschiebt, schickt trotzdem
    /// die, die er gesehen hat.
    anhaenge: Vec<AnhangAnsicht>,
    entwurf: entwuerfe::Entwurfsstand,
    /// Cc und Bcc erst auf Wunsch zeigen. Bei „Allen antworten" mit Kopie
    /// gleich offen, sonst stünde dort ein Empfänger, den niemand sieht.
    kopie_zeigen: bool,
    laeuft: bool,
    /// Das Konto hat eine HTML-Signatur: Die Maske zeigt sie unter dem Text.
    html_signatur: bool,
    /// Sie geht mit dieser Mail mit (`Entwurfsinhalt::mit_signatur`).
    mit_signatur: bool,
}

impl Schreibmaske {
    fn aus_vorlage(
        vorlage: Schreibvorlage,
        an: Option<String>,
        window: &mut Window,
        cx: &mut Context<Postfach>,
    ) -> Self {
        let nur_text = !vorlage.formatiert;
        let zitat_text = vorlage
            .zitat
            .as_ref()
            .map(|zitat| zitat_einleiten(vorlage.art, zitat));
        let text = entwuerfe::vorbelegung(vorlage.signatur.as_deref(), zitat_text.as_deref());
        // Formatiert: das Original als Dokument, eine Zitatebene tiefer.
        let dokument = (!nur_text).then(|| match &vorlage.zitat {
            Some(zitat) => mail_core::schreibdokument::zitat_dokument(
                vorlage.art != Schreibart::Weiterleiten,
                vorlage.signatur.clone(),
                zitat_kopf(vorlage.art, zitat),
                zitat.dokument.clone(),
            ),
            None => mail_core::schreibdokument::neues_dokument(vorlage.signatur.clone()),
        });
        let inhalt = Entwurfsinhalt {
            konto_id: vorlage.konto_id,
            art: vorlage.art,
            bezug_nachricht_id: vorlage.bezug_nachricht_id,
            an: an.unwrap_or_else(|| adressfeld(&vorlage.an)),
            kopie: adressfeld(&vorlage.kopie),
            blindkopie: String::new(),
            betreff: vorlage.betreff,
            text,
            mit_signatur: vorlage.html_signatur,
            dokument,
        };
        // Wer antwortet, schreibt sofort. Wer weiterleitet oder neu
        // schreibt, muss erst sagen, an wen.
        let text_zuerst = matches!(
            vorlage.art,
            Schreibart::Antworten | Schreibart::AllenAntworten
        );
        Self::bauen(
            inhalt,
            vorlage.anhaenge,
            Vec::new(),
            entwuerfe::Entwurfsstand::neu(vorlage.entwurf_id),
            text_zuerst,
            window,
            cx,
        )
    }

    /// Einen Entwurf weiterschreiben. Steht schon ein Empfänger da, geht es
    /// im Text weiter.
    fn aus_entwurf(
        entwurf: mail_core::Entwurf,
        window: &mut Window,
        cx: &mut Context<Postfach>,
    ) -> Self {
        let stand = entwuerfe::Entwurfsstand::aus(&entwurf);
        let text_zuerst = !entwurf.inhalt.an.trim().is_empty();
        Self::bauen(
            entwurf.inhalt,
            entwurf.anhaenge,
            entwurf.bilder,
            stand,
            text_zuerst,
            window,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn bauen(
        inhalt: Entwurfsinhalt,
        anhaenge: Vec<AnhangAnsicht>,
        bilder: Vec<mail_core::Bild>,
        entwurf: entwuerfe::Entwurfsstand,
        text_zuerst: bool,
        window: &mut Window,
        cx: &mut Context<Postfach>,
    ) -> Self {
        let feld = |wert: String,
                    platzhalter: &'static str,
                    window: &mut Window,
                    cx: &mut Context<Postfach>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(platzhalter)
                    .default_value(wert)
            })
        };
        let kopie_zeigen = !inhalt.kopie.is_empty() || !inhalt.blindkopie.is_empty();
        let mit_signatur = inhalt.mit_signatur;
        let an = feld(inhalt.an, "Empfänger, durch Komma getrennt", window, cx);
        let kopie = feld(inhalt.kopie, "Kopie an", window, cx);
        let blindkopie = feld(
            inhalt.blindkopie,
            "Blindkopie an — sieht sonst niemand",
            window,
            cx,
        );
        let betreff = feld(inhalt.betreff, "Betreff", window, cx);
        // Die Schreibmarke steht am Anfang — über Signatur und Zitat, wo man
        // zu schreiben anfängt. Ohne Dokument ist es ein Entwurf in „Nur
        // Text“ (oder von vor #11452).
        let nur_text = inhalt.dokument.is_none();
        let dokument = inhalt
            .dokument
            .unwrap_or_else(|| mail_core::Schreibdokument::aus_klartext(&inhalt.text));
        let text = cx.new(|cx| editor::Schreibfeld::new(dokument, bilder, nur_text, window, cx));
        if text_zuerst {
            let fokus = text.read(cx).focus_handle(cx);
            window.focus(&fokus, cx);
        } else {
            an.update(cx, |feld, cx| feld.focus(window, cx));
        }

        let mut maske = Self {
            konto_id: inhalt.konto_id,
            art: inhalt.art,
            bezug: inhalt.bezug_nachricht_id,
            kopie_zeigen,
            an,
            kopie,
            blindkopie,
            betreff,
            text,
            anhaenge,
            entwurf,
            laeuft: false,
            // Steht fest, sobald die Signatur des Kontos gelesen ist
            // (`signatur_laden`); ein Entwurf mit Signatur zeigt sie sofort.
            html_signatur: mit_signatur,
            mit_signatur,
        };
        maske.beobachten(window, cx);
        maske
    }
}

/// Liest die gewählten Dateien. Was zu groß ist, wird gar nicht erst
/// gelesen — eine 4-GB-Datei soll nicht im Speicher landen, nur um dann
/// abgelehnt zu werden.
fn dateien_lesen(pfade: &[PathBuf]) -> (Vec<Datei>, Vec<String>) {
    let mut dateien = Vec::new();
    let mut fehler = Vec::new();
    for pfad in pfade {
        let name = pfad
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Anhang".to_owned());
        let groesse = std::fs::metadata(pfad).map(|m| m.len()).unwrap_or(0);
        if groesse > mail_core::ANHAENGE_HOECHSTENS {
            fehler.push(format!(
                "„{name}“ ist {} groß — mehr als {} MB nimmt der Versand nicht an.",
                groesse_lesbar(groesse),
                mail_core::ANHAENGE_HOECHSTENS / (1024 * 1024)
            ));
            continue;
        }
        match std::fs::read(pfad) {
            Ok(inhalt) => dateien.push(Datei {
                dateiname: name,
                // Den Typ rät der Kern aus der Endung — eine Stelle für alle
                // drei Oberflächen.
                medientyp: None,
                inhalt,
            }),
            Err(grund) => fehler.push(format!("„{name}“ ließ sich nicht lesen: {grund}")),
        }
    }
    (dateien, fehler)
}

/// Adressen so, wie man sie in ein Feld tippen würde.
fn adressfeld(adressen: &[Adresse]) -> String {
    adressen
        .iter()
        .map(adresse_lesbar)
        .collect::<Vec<_>>()
        .join(", ")
}

fn adresse_lesbar(adresse: &Adresse) -> String {
    match &adresse.name {
        Some(name) if !name.trim().is_empty() && name != &adresse.adresse => {
            // Ein Komma im Namen bräche das Feld an der falschen Stelle auf.
            if name.contains(',') {
                format!("\"{name}\" <{}>", adresse.adresse)
            } else {
                format!("{name} <{}>", adresse.adresse)
            }
        }
        _ => adresse.adresse.clone(),
    }
}

/// Die Zeile über dem Zitat samt Zitat, für „Nur Text“.
fn zitat_einleiten(art: Schreibart, zitat: &mail_core::Zitat) -> String {
    format!("{}\n{}", zitat_kopf(art, zitat), zitat.text)
}

/// Die Zeile über dem Zitat. Das Datum formatiert die Oberfläche, nicht der
/// Kern — siehe `mail_core::Zitat`.
fn zitat_kopf(art: Schreibart, zitat: &mail_core::Zitat) -> String {
    use chrono::{Local, TimeZone};
    let datum = Local
        .timestamp_millis_opt(zitat.gesendet_am)
        .single()
        .map(|zeit| zeit.format("%d.%m.%Y um %H:%M").to_string())
        .unwrap_or_default();
    match art {
        Schreibart::Weiterleiten => {
            let mut kopf = format!(
                "---------- Weitergeleitete Nachricht ----------\nVon: {}\nDatum: {datum}\nBetreff: {}\nAn: {}\n",
                adresse_lesbar(&zitat.von),
                zitat.betreff,
                adressfeld(&zitat.an),
            );
            if !zitat.kopie.is_empty() {
                kopf.push_str(&format!("Kopie: {}\n", adressfeld(&zitat.kopie)));
            }
            kopf
        }
        _ => format!("Am {datum} schrieb {}:", adresse_lesbar(&zitat.von)),
    }
}

/// Die Originalansicht einer Nachricht: angefordert, gezeichnet, verortet.
struct Original {
    /// Wofür zuletzt angefordert: Breite, Skalierung, Zahl der Bilder,
    /// dunkle Oberfläche. Ändert sich eins davon, wird neu gezeichnet.
    angefordert: (f32, f32, usize, bool),
    /// Wann zum ersten Mal angefordert — für die Messung „bis sichtbar“.
    seit: Instant,
    gezeichnet: Option<Gezeichnet>,
    /// Wo die Darstellung zuletzt auf dem Schirm stand. Ein Klick kommt in
    /// Fensterkoordinaten; der Treffertest braucht sie relativ zur Mail.
    flaeche: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// Was schon einmal geholt werden sollte. Ein Bild, das nicht kommt
    /// (404, kaputt), fehlt nach jedem Neuzeichnen wieder — ohne diese
    /// Liste würde es dann jedes Mal neu angefragt, und bei einem
    /// Zählpixel hiesse das: jedes Mal eine neue Lesebestätigung.
    versucht: HashSet<String>,
    /// Was zuletzt unter dem Mauszeiger lag (Zeigerform, Linkziel).
    zeiger: mail_html::Ort,
    /// Waagerechte Rolle, wenn die Mail breiter ist als die Spalte (#11530).
    rolle: ScrollHandle,
}

impl Original {
    /// Ist die Zeichnung breiter als die Spalte, für die sie bestellt wurde?
    /// Dann rollt die Mail waagerecht.
    fn zu_breit(&self) -> bool {
        let spalte = self.angefordert.0;
        spalte >= 1.0
            && self
                .gezeichnet
                .as_ref()
                .is_some_and(|gezeichnet| gezeichnet.breite > spalte + 0.5)
    }

    /// Um so viel ist die Mail waagerecht gerollt (Punkte, ≥ 0).
    fn gerollt(&self) -> f32 {
        if self.zu_breit() {
            -f32::from(self.rolle.offset().x)
        } else {
            0.0
        }
    }
}

struct Gezeichnet {
    hoehe: f32,
    /// Logische Breite der Zeichnung: die Spalte, oder mehr, wenn die Mail
    /// breiter ist.
    breite: f32,
    /// Oberkante, Breite, Höhe (logisch) und das Bild jeder Kachel.
    kacheln: Vec<(f32, f32, f32, Arc<RenderImage>)>,
    /// Was das HTML laden wollte und nicht bekam.
    fehlende: Vec<String>,
    /// Farbe unten links im letzten Streifen, als `0xRRGGBB`: der Grund, auf
    /// dem die Mail endet. Mit ihm wird die Fläche darunter gefüllt.
    grund: Option<u32>,
}

struct Postfach {
    laufzeit: tokio::runtime::Handle,
    kern: Option<Arc<Kern>>,
    /// Zählt die begonnenen Browser-Anmeldungen (`Browserlauf::nummer`).
    browserlaeufe: u64,
    konten: Vec<KontoAnsicht>,
    gewaehltes_konto: Option<String>,
    /// Die Ordner des gewählten Kontos; die der übrigen: `nebenkonten`.
    ordner: Vec<OrdnerAnsicht>,
    nebenkonten: klappen::Nebenkonten,
    /// Welche Konten der Seitenleiste offen sind (`klappen.rs`).
    klappen: klappen::Klappzustand,
    gewaehlter_ordner: Option<String>,
    threads: Vec<ThreadZeile>,
    gewaehltes_gespraech: Option<String>,
    nachrichten: Vec<NachrichtAnsicht>,
    gespraech_laedt: bool,
    schreiben: Option<Schreibmaske>,
    /// Welche Nachrichten des offenen Gesprächs ausgeklappt sind. Ältere
    /// stehen zugeklappt als eine Zeile da — ein Verlauf mit zwölf Mails
    /// soll nicht zwölf Bildschirme lang sein.
    aufgeklappt: HashSet<String>,
    /// Nachrichten, deren Zitate eingeblendet sind.
    zitate_offen: HashSet<String>,
    /// Nachrichten, deren zitierter Verlauf gezeigt wird. Ausgeblendet ist
    /// er nur, wo der Kern ihn im Gespräch belegt hat (`faden.rs`).
    verlauf_offen: HashSet<String>,
    /// Nachrichten, deren wiederholte Signatur ganz gezeigt wird.
    signatur_offen: HashSet<String>,
    /// Ältere gelesene Nachrichten stehen gebündelt als „N weitere“, bis
    /// jemand das Bündel öffnet.
    buendel_offen: bool,
    /// „Gesendet“ wartet auf das Ende des ersten Eingangs-Abgleichs. Beide
    /// teilen sich eine IMAP-Verbindung; käme „Gesendet“ zuerst dran, wäre
    /// der Eingang doppelt so spät da (gemessen in
    /// `mail-core/tests/gesendet_gegen_greenmail.rs`).
    gesendet_faellig: bool,
    /// Die gefalteten Fassungen als Dokument für die schlichte Ansicht, je
    /// Nachricht: ohne Verlauf, ohne Verlauf und Signatur. Einmal beim
    /// Eintreffen zerlegt, nicht bei jedem Zeichnen.
    gefaltet: HashMap<String, (Option<Dokument>, Option<Dokument>)>,
    /// Geladene Bilder, je Nachricht und Quelle.
    bilder: HashMap<(String, String), Arc<Image>>,
    /// Nachrichten, deren externe Bilder laden dürfen: angeklickt, oder
    /// der Absender ist freigegeben.
    fremdbilder: HashSet<String>,
    /// Absender, deren Bilder ohne Nachfrage laden (`bilderfreigabe.rs`).
    bilderfreigaben: bilderfreigabe::Bilderfreigaben,
    /// Ein angeklickter Verweis, der auf Bestätigung wartet.
    verweis_frage: Option<verweis::Rueckfrage>,
    /// Die Originalansicht, in der gerade Text markiert ist.
    auswahl_original: Option<String>,
    /// Ein Mausdruck in einer Originalansicht, solange er hält.
    ziehen: Option<markieren::Ziehen>,
    /// Das Ziel des Verweises unter dem Mauszeiger, unten eingeblendet.
    zeiger_ziel: Option<String>,
    /// HTML-Mails in der Originalansicht (Blitz, so wie der Absender sie
    /// gemeint hat). Aus: die schlichte Ansicht aus dem flachen Dokument.
    originalansicht: bool,
    /// Zeichnet die Originalansicht auf einem eigenen Faden.
    zeichner: mail_html::Zeichner,
    /// Gezeichnete Originalansichten, je Nachricht.
    originale: HashMap<String, Original>,
    laedt: bool,
    felder: Felder,
    /// Der Signaturteil der Einstellungen (#11448).
    signaturformular: signatur::SignaturFormular,
    signaturen: signatur::Signaturen,
    /// Offen, wenn die Einstellungen gezeigt werden. Sie ersetzen dann
    /// Gesprächsliste und Lesespalte.
    einstellungen: Option<Einstellungen>,
    hinweis: Option<String>,
    /// Hell, Dunkel oder wie das System.
    farbmodus: Farbmodus,
    farbschema: Farbschema,
    /// Die Schrift für Mails ohne Schriftangabe (`mailschrift.rs`).
    mailschrift: mail_html::Vorgabeschrift,
    /// Die Schriftauswahl der Einstellungen, angelegt beim ersten Öffnen
    /// (die Liste der Schriften braucht einen Suchlauf), samt Abo.
    schriftauswahl: Option<(Entity<mailschrift::Schriftauswahl>, Subscription)>,
    /// Systembenachrichtigung bei neuer Post, an oder aus.
    benachrichtigungen: benachrichtigung::Benachrichtigungen,
    /// Neue Post, die sich gleich meldet, und gezeigte Meldungen für den
    /// Klick (`benachrichtigung.rs`).
    postmeldungen: benachrichtigung::Postmeldungen,
    /// Die Uhr, nach der wartende Post sich meldet.
    _meldeuhr: Option<Task<()>>,
    /// Hört auf das Erscheinungsbild des Fensters — wirkt nur bei
    /// „Wie das System“.
    _erscheinungsbild: Subscription,
    /// Hält das gewählte Konto frisch, ohne Klick (Klingel und Takt im
    /// Kern). Wird ersetzt, wenn ein anderes Konto gewählt wird; die alte
    /// endet dabei von selbst.
    beobachtung: Option<Arc<mail_core::Beobachtung>>,
    /// Filter und Sortierung der Gesprächsliste (`listenwahl.rs`).
    listenwahl: listenwahl::Listenwahl,
    /// Bildlauf der Gesprächsliste. Gemerkt, damit neue Post oben die
    /// Zeilen, die man gerade ansieht, nicht wegschiebt.
    liste_bildlauf: UniformListScrollHandle,
    /// Kommt das Fenster wieder nach vorn, wird sofort abgeglichen statt
    /// auf den nächsten Takt zu warten.
    _fensteraktiv: Subscription,
    /// Zählt, wie oft das offene Gespräch gelesen oder eine Gelesen-Flagge
    /// gesetzt wurde. Eine Antwort des Kerns, die zu einem älteren Stand
    /// gehört, darf den neueren nicht überschreiben.
    gespraech_stand: u64,
    /// Während das Gespräch noch lud, kam Post in seinen Ordner: danach
    /// einmal nachladen.
    gespraech_nochmal: bool,
    /// Bildlauf der Trefferliste, aus demselben Grund gemerkt wie
    /// `liste_bildlauf`.
    treffer_bildlauf: UniformListScrollHandle,
    /// Das Suchfeld über der Gesprächsliste.
    suchfeld: Entity<InputState>,
    /// Gesetzt, solange etwas im Suchfeld steht: Dann zeigt die Liste
    /// Treffer statt des Ordners.
    suchergebnis: Option<Suchergebnis>,
    /// Die Eingabe, nach der gerade beim Server gesucht wird — solange
    /// gesetzt, steht statt des Knopfs „Suche auf dem Server …“ da.
    serversuche: Option<String>,
    /// Der Ordner, aus dem das offene Gespräch stammt. Meist der gewählte;
    /// ein Suchtreffer kann aus jedem Ordner des Kontos kommen.
    gespraech_ordner: Option<String>,
    /// Der Fokus des Fensters selbst, damit Strg+F, „/“ und Esc auch
    /// ankommen, wenn kein Feld den Fokus hat.
    fokus: FocusHandle,
    _suche: Subscription,
    /// Auswahl, Ziehen, Rückgängig, Schlummern (`ziehen.rs`).
    ablage: ziehen::Ziehen,
    /// Vorschläge aus nanohive (`vorschlaege.rs`).
    vorschlaege: vorschlaege::Bereich,
}

impl Postfach {
    fn neu(laufzeit: tokio::runtime::Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (meldungen_rein, meldungen) = tokio::sync::mpsc::unbounded_channel();
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: datenverzeichnis(),
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(meldungen_rein)),
        );

        // Ohne Kern gibt es keine App — aber ein Fenster mit der Begründung
        // ist besser als ein Absturz beim Start, bei dem niemand die Meldung
        // sieht.
        let (kern, hinweis) = match kern {
            Ok(kern) => {
                #[cfg(feature = "test-support")]
                browseranmeldung::testanbieter(&kern);
                (Some(kern), None)
            }
            Err(fehler) => (None, Some(fehler.to_string())),
        };

        let suchfeld = cx.new(|cx| {
            InputState::new(window, cx).placeholder(concat!("Suchen  (", taste!("F"), " oder /)"))
        });
        let suche = cx.subscribe_in(&suchfeld, window, |dies, _feld, ereignis, window, cx| {
            match ereignis {
                InputEvent::Change => dies.suchen(window, cx),
                // Enter heisst: auch beim Server. Nur dann, nicht je Taste —
                // bei IMAP ist das ein Befehl je Ordner.
                InputEvent::PressEnter { .. } => dies.auf_dem_server_suchen(window, cx),
                _ => {}
            }
        });
        let fokus = cx.focus_handle();
        window.focus(&fokus, cx);

        let mut postfach = Self {
            laufzeit,
            kern,
            browserlaeufe: 0,
            konten: Vec::new(),
            gewaehltes_konto: None,
            ordner: Vec::new(),
            nebenkonten: Default::default(),
            klappen: klappen::Klappzustand::lesen_aus(&klappen::Klappzustand::datei(
                &datenverzeichnis(),
            )),
            gewaehlter_ordner: None,
            threads: Vec::new(),
            gewaehltes_gespraech: None,
            nachrichten: Vec::new(),
            gespraech_laedt: false,
            schreiben: None,
            aufgeklappt: HashSet::new(),
            zitate_offen: HashSet::new(),
            verlauf_offen: HashSet::new(),
            signatur_offen: HashSet::new(),
            buendel_offen: false,
            gesendet_faellig: false,
            gefaltet: HashMap::new(),
            bilder: HashMap::new(),
            fremdbilder: HashSet::new(),
            bilderfreigaben: Default::default(),
            verweis_frage: None,
            auswahl_original: None,
            ziehen: None,
            zeiger_ziel: None,
            originalansicht: true,
            zeichner: mail_html::Zeichner::starten(),
            originale: HashMap::new(),
            laedt: false,
            felder: Felder::neu(window, cx),
            signaturformular: signatur::SignaturFormular::neu(window, cx),
            signaturen: signatur::Signaturen::default(),
            einstellungen: None,
            hinweis,
            farbmodus: Farbmodus::gespeichert(),
            farbschema: Farbschema::lesen_aus(&Farbschema::datei(&datenverzeichnis())),
            mailschrift: mailschrift::lesen_aus(&mailschrift::datei(&datenverzeichnis())),
            schriftauswahl: None,
            benachrichtigungen: benachrichtigung::Benachrichtigungen::lesen_aus(
                &benachrichtigung::Benachrichtigungen::datei(&datenverzeichnis()),
            ),
            postmeldungen: Default::default(),
            _meldeuhr: None,
            _erscheinungsbild: cx.observe_window_appearance(window, |dies, window, cx| {
                // Das Fenster meldet sich auch ohne echten Wechsel (beim
                // Start mehrmals). Neu gefärbt wird nur, wenn sich etwas ändert.
                let modus = dies.farbmodus.aufgeloest(window.appearance());
                if dies.farbmodus == Farbmodus::System && cx.theme().mode != modus {
                    tracing::info!(?modus, "System wechselt die Darstellung");
                    dies.farbschema.anwenden(modus, cx);
                }
            }),
            beobachtung: None,
            liste_bildlauf: UniformListScrollHandle::new(),
            _fensteraktiv: cx.observe_window_activation(window, |dies, window, cx| {
                if window.is_window_active() {
                    // Wer hinsieht, sieht die neue Post in der Liste.
                    dies.postmeldungen.verwerfen();
                    // Was ohne Netz nicht kam, noch einmal versuchen.
                    dies.nebenkonten_laden(window, cx);
                }
                if window.is_window_active()
                    && let Some(beobachtung) = &dies.beobachtung
                {
                    beobachtung.anstossen();
                }
            }),
            gespraech_stand: 0,
            gespraech_nochmal: false,
            treffer_bildlauf: UniformListScrollHandle::new(),
            suchfeld,
            suchergebnis: None,
            serversuche: None,
            gespraech_ordner: None,
            listenwahl: Default::default(),
            fokus,
            _suche: suche,
            ablage: Default::default(),
            vorschlaege: Default::default(),
        };
        let selbst = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            selbst
                .update(cx, |dies, cx| dies.fenster_schliessen(cx))
                .unwrap_or(true)
        });
        postfach.meldungen_hoeren(meldungen, window, cx);
        Self::benachrichtigung_beantworten(window, cx);
        // Beim Start stand noch kein Fenster; dessen Erscheinungsbild ist
        // unter Linux das verlässlichere (gpui-kit #104).
        if postfach.farbmodus == Farbmodus::System {
            let modus = postfach.farbmodus.aufgeloest(window.appearance());
            postfach.farbschema.anwenden(modus, cx);
        }
        postfach.konten_laden(window, cx);
        postfach.suche_nachbauen();
        postfach.vorschlaege_beobachten(window, cx);
        postfach
    }

    /// Trägt im Hintergrund in den Suchindex nach, was dort fehlt — auf
    /// Geräten mit Bestand von vor dem Index einmal alles, sonst nichts.
    ///
    /// Stapelweise, jeder Stapel für sich festgeschrieben: Wird die App
    /// mittendrin beendet, macht der nächste Start beim Rest weiter. Die
    /// Oberfläche wartet nicht darauf; was noch fehlt, findet die Suche bis
    /// dahin nur über Betreff und Absender.
    fn suche_nachbauen(&self) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.laufzeit.spawn(async move {
            let beginn = Instant::now();
            let mut gesamt = 0u64;
            loop {
                match kern.suche_nachtragen(NACHBAU_STAPEL).await {
                    Ok(0) => break,
                    Ok(anzahl) => gesamt += u64::from(anzahl),
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Suchindex: Nachbau abgebrochen");
                        return;
                    }
                }
                // Zwischen zwei Stapeln die Datenbank freigeben — Liste und
                // Lesen sollen nicht hinter dem Nachbau anstehen.
                tokio::task::yield_now().await;
            }
            if gesamt > 0 {
                tracing::info!(
                    anzahl = gesamt,
                    ms = beginn.elapsed().as_millis() as u64,
                    "Suchindex nachgetragen"
                );
            }
        });
    }

    /// Sucht, was im Suchfeld steht, im gewählten Konto. Bei jedem
    /// Tastendruck — die Suche im eigenen Bestand braucht Millisekunden.
    /// Antworten kommen in beliebiger Reihenfolge zurück; es zählt nur die,
    /// die zur jetzigen Eingabe passt.
    fn suchen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let eingabe = self.suchfeld.read(cx).value().to_string();
        let (Some(kern), Some(konto)) = (self.kern.clone(), self.gewaehltes_konto.clone()) else {
            return;
        };
        if eingabe.trim().is_empty() {
            self.suchergebnis = None;
            cx.notify();
            return;
        }
        self.im_kern(
            window,
            cx,
            async move { kern.suchen(konto, eingabe, SUCHTREFFER).await },
            |dies, ergebnis, _window, cx| match ergebnis {
                Ok(ergebnis) => {
                    // Die Antwort des Servers auf dieselbe Eingabe ist schon
                    // da: Die lokale weiss weniger.
                    let schon_beim_server = dies
                        .suchergebnis
                        .as_ref()
                        .is_some_and(|da| !da.nur_lokal && da.abfrage == ergebnis.abfrage);
                    if !schon_beim_server
                        && dies.suchfeld.read(cx).value().as_ref() == ergebnis.abfrage.as_str()
                    {
                        // Eine andere Eingabe ist eine andere Liste: von oben.
                        dies.treffer_bildlauf
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.0), px(0.0)));
                        dies.suchergebnis = Some(ergebnis);
                        cx.notify();
                    }
                }
                Err(fehler) => {
                    tracing::warn!(%fehler, "Suche fehlgeschlagen");
                    dies.hinweis = Some(fehler.to_string());
                }
            },
        );
    }

    /// „Auch auf dem Server suchen“: findet, was hier nicht liegt, und legt
    /// es ab. Die Antwort kommt über dieselbe Trefferliste; sie gilt nur,
    /// wenn im Feld noch dasselbe steht.
    fn auf_dem_server_suchen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let eingabe = self.suchfeld.read(cx).value().to_string();
        let (Some(kern), Some(konto)) = (self.kern.clone(), self.gewaehltes_konto.clone()) else {
            return;
        };
        if eingabe.trim().is_empty() || self.serversuche.as_deref() == Some(eingabe.as_str()) {
            return;
        }
        self.serversuche = Some(eingabe.clone());
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move { kern.suchen_auf_server(konto, eingabe, SUCHTREFFER).await },
            |dies, ergebnis, _window, cx| {
                let gilt = |dies: &Self, abfrage: &str, cx: &mut Context<Self>| {
                    dies.suchfeld.read(cx).value().as_ref() == abfrage
                };
                match ergebnis {
                    Ok(ergebnis) => {
                        if dies.serversuche.as_deref() == Some(ergebnis.abfrage.as_str()) {
                            dies.serversuche = None;
                        }
                        if gilt(dies, &ergebnis.abfrage, cx) {
                            tracing::info!(
                                treffer = ergebnis.treffer.len(),
                                nicht_durchsucht = ergebnis.nicht_durchsucht.len(),
                                "Suche auf dem Server"
                            );
                            let alt = dies
                                .suchergebnis
                                .take()
                                .map(|alt| alt.treffer)
                                .unwrap_or_default();
                            let mut ergebnis = ergebnis;
                            ergebnis.treffer = treffer_zusammenfuehren(&alt, ergebnis.treffer);
                            dies.suchergebnis = Some(ergebnis);
                        }
                    }
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Suche auf dem Server fehlgeschlagen");
                        dies.serversuche = None;
                        dies.hinweis = Some(format!("Suche auf dem Server: {fehler}"));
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
    fn suche_nachladen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(konto), Some(abfrage)) = (
            self.kern.clone(),
            self.gewaehltes_konto.clone(),
            self.suchergebnis
                .as_ref()
                .map(|ergebnis| ergebnis.abfrage.clone()),
        ) else {
            return;
        };
        let angefragt = konto.clone();
        self.im_kern(
            window,
            cx,
            async move { kern.suchen(konto, abfrage, SUCHTREFFER).await },
            move |dies, ergebnis, _window, cx| {
                let mut neu = match ergebnis {
                    Ok(neu) => neu,
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Suche nicht nachgezogen");
                        return;
                    }
                };
                // Inzwischen weitergetippt, Suche zu oder anderes Konto?
                if dies.gewaehltes_konto.as_deref() != Some(angefragt.as_str())
                    || dies.suchfeld.read(cx).value().as_ref() != neu.abfrage.as_str()
                {
                    return;
                }
                let Some(alt) = dies.suchergebnis.take() else {
                    return;
                };
                // War schon beim Server gesucht, bleibt das so: Die Funde,
                // die der eigene Index nicht trifft (Teilwort, Körper fehlt),
                // fielen sonst beim nächsten Abgleich wieder heraus.
                if !alt.nur_lokal {
                    let fehlend: Vec<Suchtreffer> = alt
                        .treffer
                        .iter()
                        .filter(|treffer| !neu.treffer.iter().any(|n| selber_treffer(treffer, n)))
                        .cloned()
                        .collect();
                    neu.treffer.extend(fehlend);
                    neu.nur_lokal = false;
                    neu.nicht_durchsucht = alt.nicht_durchsucht.clone();
                }
                neu.treffer = treffer_zusammenfuehren(&alt.treffer, neu.treffer);
                tracing::info!(anzahl = neu.treffer.len(), "Suche nachgezogen");
                dies.treffer_ohne_wegrutschen(&alt.treffer, &neu.treffer);
                dies.suchergebnis = Some(neu);
                cx.notify();
            },
        );
    }

    /// Hält den obersten sichtbaren Treffer an seiner Stelle auf dem Schirm.
    /// Ganz oben bleibt es oben, wie in der Gesprächsliste.
    fn treffer_ohne_wegrutschen(&self, alt: &[Suchtreffer], neu: &[Suchtreffer]) {
        let zustand = self.treffer_bildlauf.0.borrow();
        let versatz = zustand.base_handle.offset();
        if alt.is_empty() || versatz.y >= px(0.0) {
            return;
        }
        let Some(groesse) = zustand.last_item_size else {
            return;
        };
        let zeilenhoehe = groesse.contents.height / alt.len() as f32;
        let oberster = (-versatz.y / zeilenhoehe) as usize;
        let verschoben = zeilen_verschoben(alt, neu, oberster);
        if verschoben != 0 {
            let y = (versatz.y - zeilenhoehe * verschoben as f32).min(px(0.0));
            zustand.base_handle.set_offset(point(versatz.x, y));
        }
    }

    /// Strg+F oder „/“: ins Suchfeld, vorhandenen Text markiert.
    fn suche_oeffnen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.einstellungen.is_some() || (self.schreiben.is_some() && !self.vorschlaege.offen) {
            return;
        }
        self.vorschlaege.offen = false;
        self.suchfeld.update(cx, |feld, cx| {
            feld.focus(window, cx);
            feld.select_all(window, cx);
        });
    }

    /// Esc: Suchfeld leeren, zurück zur Liste des gewählten Ordners. Ein
    /// Gespräch aus einem anderen Ordner schliesst mit — es gehört nicht zu
    /// der Liste, die jetzt wieder dasteht.
    fn suche_beenden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.suchergebnis.is_none() && self.suchfeld.read(cx).value().is_empty() {
            return;
        }
        self.suchfeld
            .update(cx, |feld, cx| feld.set_value("", window, cx));
        self.suchergebnis = None;
        if self.gespraech_ordner.is_some() && self.gespraech_ordner != self.gewaehlter_ordner {
            self.zurueck(cx);
        }
        window.focus(&self.fokus, cx);
        cx.notify();
    }

    /// An oder aus, sofort und für das nächste Mal. Wie bei der Darstellung:
    /// Geht das Speichern nicht, gilt die Wahl bis zum Beenden.
    fn benachrichtigungen_waehlen(&mut self, an: bool, cx: &mut Context<Self>) {
        self.benachrichtigungen = benachrichtigung::Benachrichtigungen { an };
        if !an {
            self.postmeldungen.verwerfen();
        }
        if let Err(fehler) =
            self.benachrichtigungen
                .speichern_in(&benachrichtigung::Benachrichtigungen::datei(
                    &datenverzeichnis(),
                ))
        {
            tracing::warn!(%fehler, "Benachrichtigungen nicht gespeichert");
            self.hinweis = Some(format!(
                "Benachrichtigungen gelten bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
        cx.notify();
    }

    /// Neue Post meldet sich als Systembenachrichtigung — nur wenn das
    /// Fenster nicht vorn ist (sonst sieht man sie in der Liste) und nur,
    /// wenn es in den Einstellungen an ist. Sie wartet kurz, damit ein Schub
    /// eine Meldung wird (`benachrichtigung::SAMMELN`).
    fn neue_post(
        &mut self,
        konto_id: String,
        ordner_id: String,
        nachrichten: Vec<mail_core::NeueNachricht>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.benachrichtigungen.an || window.is_window_active() {
            return;
        }
        if self
            .postmeldungen
            .vormerken(konto_id, ordner_id, nachrichten)
        {
            let uhr = cx.background_executor().timer(benachrichtigung::SAMMELN);
            self._meldeuhr = Some(cx.spawn_in(window, async move |dies, cx| {
                uhr.await;
                dies.update_in(cx, |dies, window, cx| dies.post_melden(window, cx))
                    .ok();
            }));
        }
    }

    /// Die Uhr ist abgelaufen: je Konto eine Meldung. Kam das Fenster
    /// inzwischen nach vorn, hat `verwerfen` die Warteschlange schon geleert.
    fn post_melden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._meldeuhr = None;
        if !self.benachrichtigungen.an || window.is_window_active() {
            self.postmeldungen.verwerfen();
            return;
        }
        for (kennung, gemeldet) in self.postmeldungen.faellig() {
            let konto = if self.konten.len() > 1 {
                self.konten
                    .iter()
                    .find(|konto| konto.id == gemeldet.konto_id)
                    .map(|konto| konto.beschriftung.clone())
            } else {
                None
            };
            let (ueberschrift, text) =
                benachrichtigung::meldung(konto.as_deref(), &gemeldet.nachrichten);
            tracing::info!(
                anzahl = gemeldet.nachrichten.len(),
                "Systembenachrichtigung: neue Post"
            );
            cx.show_system_notification(SystemNotification {
                tag: kennung.into(),
                title: ueberschrift.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }

    /// Ein Klick auf die Benachrichtigung öffnet, worum es ging: bei einer
    /// Nachricht das Gespräch, bei mehreren den Eingang — und bittet, das
    /// Fenster nach vorn zu holen. Ob der Compositor das ohne frische
    /// Eingabe im Fenster erlaubt, entscheidet er (siehe GPUI `activate`).
    fn benachrichtigung_beantworten(window: &mut Window, cx: &mut Context<Self>) {
        let selbst = cx.weak_entity();
        let fenster = window.window_handle();
        cx.on_system_notification_response(move |antwort, cx| {
            let selbst = selbst.clone();
            let _ = fenster.update(cx, |_, window, cx| {
                let _ = selbst.update(cx, |dies, cx| {
                    dies.benachrichtigung_geklickt(&antwort.tag, window, cx)
                });
                window.activate_window();
            });
        });
    }

    fn benachrichtigung_geklickt(
        &mut self,
        kennung: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(gemeldet) = self.postmeldungen.angeklickt(kennung) else {
            tracing::info!(%kennung, "Benachrichtigung angeklickt, aber nicht mehr bekannt");
            return;
        };
        tracing::info!(
            anzahl = gemeldet.nachrichten.len(),
            "Benachrichtigung angeklickt"
        );
        self.vorschlaege.offen = false;
        if self.einstellungen.is_some() {
            self.einstellungen_schliessen(cx);
        }
        if self.gewaehltes_konto.as_deref() != Some(gemeldet.konto_id.as_str()) {
            // Ein anderes Konto: Wählen öffnet dessen Eingang.
            self.konto_klappen(&gemeldet.konto_id, true, window, cx);
            return self.konto_waehlen(gemeldet.konto_id, window, cx);
        }
        if self.gewaehlter_ordner.as_deref() != Some(gemeldet.ordner_id.as_str())
            || self.suchergebnis.is_some()
        {
            self.ordner_waehlen(gemeldet.ordner_id.clone(), window, cx);
        }
        if let [eine] = gemeldet.nachrichten.as_slice() {
            self.gespraech_oeffnen(gemeldet.ordner_id, eine.thread_id.clone(), window, cx);
        }
    }

    /// Die Wahl aus den Einstellungen: sofort anwenden, dann merken. Kann
    /// sie nicht gespeichert werden, gilt sie trotzdem bis zum Beenden —
    /// und der Hinweis sagt, dass sie danach weg ist.
    fn farbmodus_waehlen(&mut self, modus: Farbmodus, window: &mut Window, cx: &mut Context<Self>) {
        self.farbmodus = modus;
        self.farbschema
            .anwenden(modus.aufgeloest(window.appearance()), cx);
        if let Err(fehler) = modus.speichern() {
            tracing::warn!(%fehler, "Darstellung nicht gespeichert");
            self.hinweis = Some(format!(
                "Darstellung gilt bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
        cx.notify();
    }

    /// Das Farbschema aus den Einstellungen (#11628), wie die Darstellung:
    /// sofort anwenden, dann merken.
    fn farbschema_waehlen(
        &mut self,
        schema: Farbschema,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.farbschema = schema;
        schema.anwenden(self.farbmodus.aufgeloest(window.appearance()), cx);
        if let Err(fehler) = schema.speichern_in(&Farbschema::datei(&datenverzeichnis())) {
            tracing::warn!(%fehler, "Farbschema nicht gespeichert");
            self.hinweis = Some(format!(
                "Farbschema gilt bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
        cx.notify();
    }

    /// Die Schriftwahl aus den Einstellungen (#11585): sofort anwenden — die
    /// offenen Originale werden neu angefordert —, dann merken.
    fn mailschrift_waehlen(&mut self, vorgabe: mail_html::Vorgabeschrift, cx: &mut Context<Self>) {
        if self.mailschrift == vorgabe {
            return;
        }
        self.mailschrift = vorgabe;
        for original in self.originale.values_mut() {
            original.angefordert = Default::default();
        }
        if let Err(fehler) =
            mailschrift::speichern_in(&self.mailschrift, &mailschrift::datei(&datenverzeichnis()))
        {
            tracing::warn!(%fehler, "Mailschrift nicht gespeichert");
            self.hinweis = Some(format!(
                "Schrift gilt bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
        cx.notify();
    }

    fn schriftauswahl_anlegen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.schriftauswahl.is_some() {
            return;
        }
        let auswahl = mailschrift::auswahl(&self.mailschrift, window, cx);
        let abo = cx.subscribe(&auswahl, |dies, _, ereignis, cx| {
            let SelectEvent::Confirm(wert) = ereignis;
            let vorgabe = mail_html::Vorgabeschrift {
                gattung: dies.mailschrift.gattung,
                schrift: mailschrift::schrift_aus_auswahl(wert.as_ref()),
            };
            dies.mailschrift_waehlen(vorgabe, cx);
        });
        self.schriftauswahl = Some((auswahl, abo));
    }

    /// Liest die Ereignisse des Kerns im Faden der Oberfläche. Kommen mehrere
    /// auf einmal (der Beobachter gleicht oft mehrere Ordner hintereinander
    /// ab), werden sie zusammen behandelt — eine Liste liest man einmal neu,
    /// nicht fünfmal.
    fn meldungen_hoeren(
        &mut self,
        mut meldungen: tokio::sync::mpsc::UnboundedReceiver<Ereignis>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |dies, cx| {
            while let Some(erste) = meldungen.recv().await {
                let mut alle = vec![erste];
                while let Ok(weitere) = meldungen.try_recv() {
                    alle.push(weitere);
                }
                if dies
                    .update_in(cx, |dies, window, cx| dies.kern_meldet(alle, window, cx))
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
    fn kern_meldet(
        &mut self,
        ereignisse: Vec<Ereignis>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut zaehler: Vec<String> = Vec::new();
        let mut liste = false;
        let mut gespraech = false;
        let mut geaenderte_ordner: Vec<String> = Vec::new();
        if ereignisse
            .iter()
            .any(|ereignis| matches!(ereignis, Ereignis::VorschlaegeGeaendert))
        {
            self.vorschlaege_nachlesen(window, cx);
        }
        for ereignis in ereignisse {
            if let Ereignis::KontoZustand {
                konto_id,
                gesundheit,
            } = ereignis
            {
                if let Some(konto) = self.konten.iter_mut().find(|konto| konto.id == konto_id) {
                    konto.gesundheit = gesundheit;
                    cx.notify();
                }
            } else if let Ereignis::NeuePost {
                konto_id,
                ordner_id,
                nachrichten,
            } = ereignis
            {
                self.neue_post(konto_id, ordner_id, nachrichten, window, cx);
            } else if let Ereignis::AbgleichFertig {
                konto_id,
                ordner_id,
                geaendert,
                ..
            } = ereignis
            {
                if self.gewaehlter_ordner.as_deref() == Some(ordner_id.as_str()) {
                    self.listenwahl.blaettern.wieder_erreichbar();
                    cx.notify();
                }
                if !geaendert {
                    continue;
                }
                let eigenes = self.gewaehltes_konto.as_deref() == Some(konto_id.as_str());
                if !zaehler.contains(&konto_id) {
                    zaehler.push(konto_id);
                }
                liste |= self.gewaehlter_ordner.as_deref() == Some(ordner_id.as_str());
                gespraech |= self.gespraech_ordner.as_deref() == Some(ordner_id.as_str());
                if eigenes && !geaenderte_ordner.contains(&ordner_id) {
                    geaenderte_ordner.push(ordner_id);
                }
            }
        }
        for konto_id in zaehler {
            self.zahlen_auffrischen(konto_id, window, cx);
        }
        if liste {
            self.liste_nachladen(window, cx);
        }
        if gespraech {
            self.gespraech_nachladen(window, cx);
        }
        if self.suchergebnis.is_some() && !geaenderte_ordner.is_empty() {
            self.suche_nachladen(window, cx);
            self.texte_fuer_suche_holen(geaenderte_ordner, window, cx);
        }
    }

    /// Ein Abgleich bringt nur Kopfzeilen. Passt eine neue Mail allein über
    /// ihren Text zur offenen Suche, findet sie sich erst, wenn der Text da
    /// ist — also holen und dann noch einmal suchen.
    fn texte_fuer_suche_holen(
        &mut self,
        ordner: Vec<String>,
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
                let mut geholt = 0;
                for ordner_id in ordner {
                    match kern.vorladen(ordner_id, VORLADEN).await {
                        Ok(anzahl) => geholt += anzahl,
                        Err(fehler) => tracing::warn!(%fehler, "Vorladen fehlgeschlagen"),
                    }
                }
                geholt
            },
            |dies, geholt, window, cx| {
                if geholt > 0 {
                    dies.suche_nachladen(window, cx);
                }
            },
        );
    }

    /// Das offene Gespräch still nachziehen. Neue Nachrichten kommen
    /// zugeklappt und ungelesen dazu; nichts wird dabei als gelesen gesetzt.
    /// Was schon dasteht, bleibt unangetastet — aufgeklappte Karten,
    /// Zitate, Bilder, Originalansicht, Bildlauf.
    fn gespraech_nachladen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Lädt es noch, war dessen Anfrage vielleicht schon vor der neuen
        // Post durch: danach noch einmal.
        if self.gespraech_laedt {
            self.gespraech_nochmal = true;
            return;
        }
        let Some((kern, ordner_id, thread_id)) = self.gespraech_bezug() else {
            return;
        };
        self.gespraech_stand += 1;
        let stand = self.gespraech_stand;
        let angefragt = (ordner_id.clone(), thread_id.clone());
        self.im_kern(
            window,
            cx,
            async move { kern.gespraech(ordner_id, thread_id).await },
            move |dies, ergebnis, window, cx| {
                // Inzwischen geschlossen, ein anderes Gespräch, eine neuere Anfrage oder
                // eine gesetzte Flagge (die fragt selbst noch einmal).
                let offen = dies
                    .gespraech_bezug()
                    .map(|(_, ordner_id, thread_id)| (ordner_id, thread_id));
                if dies.gespraech_stand != stand || offen != Some(angefragt) {
                    return;
                }
                let frisch = match ergebnis {
                    Ok(frisch) => frisch,
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Gespräch nicht nachgezogen");
                        return;
                    }
                };
                let vorher: HashMap<String, Option<mail_core::Faltung>> = dies
                    .nachrichten
                    .iter()
                    .map(|nachricht| (nachricht.id.clone(), nachricht.faltung.clone()))
                    .collect();
                let neue = nachrichten_nachziehen(&mut dies.nachrichten, frisch);
                // Hat sich eine Faltung geändert, zeichnet ihr Original neu.
                let geaendert: Vec<String> = dies
                    .nachrichten
                    .iter()
                    .filter(|nachricht| {
                        vorher
                            .get(&nachricht.id)
                            .is_some_and(|alt| *alt != nachricht.faltung)
                    })
                    .map(|nachricht| nachricht.id.clone())
                    .collect();
                for id in geaendert {
                    dies.neu_zeichnen(&id);
                }
                dies.gefaltet = gefaltete_dokumente(&dies.nachrichten);
                if !neue.is_empty() {
                    tracing::info!(anzahl = neue.len(), "Gespräch nachgezogen");
                }
                dies.inline_bilder_laden(&neue, window, cx);
                dies.bilderstand_holen(window, cx);
                cx.notify();
            },
        );
    }

    /// Inline-Bilder stecken in der Mail selbst und verraten niemandem
    /// etwas: Die werden gleich geholt.
    fn inline_bilder_laden(
        &mut self,
        nachricht_ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inline: Vec<(String, String)> = self
            .nachrichten
            .iter()
            .filter(|nachricht| nachricht_ids.contains(&nachricht.id))
            .flat_map(|nachricht| {
                bildquellen(nachricht)
                    .into_iter()
                    .filter(|quelle| quelle.starts_with("cid:"))
                    .map(|quelle| (nachricht.id.clone(), quelle))
            })
            .collect();
        for (nachricht_id, quelle) in inline {
            self.bild_laden(nachricht_id, quelle, window, cx);
        }
    }

    /// Die Gesprächsliste still aus dem Bestand neu lesen: kein „lädt…",
    /// keine geleerte Liste. Die Zeilen werden getauscht, die Liste bleibt
    /// dieselbe — Auswahl (über die Kennung) und Bildlaufstelle bleiben.
    fn liste_nachladen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(ordner)) = (self.kern.clone(), self.gewaehlter_ordner.clone()) else {
            return;
        };
        // Läuft gerade ein Ordnerwechsel, liest der die Liste ohnehin.
        if self.laedt {
            return;
        }
        let anfrage = self.listenanfrage(ordner);
        let angefragt = anfrage.clone();
        self.im_kern(
            window,
            cx,
            async move { anfrage.lesen(&kern).await },
            move |dies, liste, window, cx| {
                if !dies.anfrage_gilt(&angefragt) || dies.laedt {
                    return;
                }
                if dies.anfrage_zu_kurz(&angefragt) {
                    dies.liste_nachladen(window, cx);
                    return;
                }
                match liste {
                    Ok(liste) => {
                        tracing::info!(anzahl = liste.seite.zeilen.len(), "Gesprächsliste nachgezogen");
                        dies.oben_einfuegen_ohne_wegrutschen(&liste.seite.zeilen);
                        dies.liste_uebernehmen(liste);
                        cx.notify();
                    }
                    Err(fehler) => tracing::warn!(%fehler, "Liste nicht nachgezogen"),
                }
            },
        );
    }

    /// Kommen oben Zeilen dazu, während weiter unten gelesen wird, rückt der
    /// Bildlauf um genau diese Zeilen nach: Was man ansah, bleibt stehen.
    /// Ganz oben bleibt es oben — dort will man die neue Post sehen.
    fn oben_einfuegen_ohne_wegrutschen(&self, neu: &[ThreadZeile]) {
        let Some(erste_alte) = self.threads.first() else {
            return;
        };
        let dazu = neu
            .iter()
            .position(|zeile| zeile.thread_id == erste_alte.thread_id)
            .unwrap_or(0);
        let zustand = self.liste_bildlauf.0.borrow();
        let versatz = zustand.base_handle.offset();
        if dazu == 0 || versatz.y >= px(0.0) || self.threads.is_empty() {
            return;
        }
        zustand
            .base_handle
            .set_offset(point(versatz.x, versatz.y - px(ZEILENHOEHE) * dazu as f32));
    }

    /// Schickt Arbeit an den Kern und holt das Ergebnis in den Faden der
    /// Oberfläche zurück.
    ///
    /// Die Arbeit läuft auf der tokio-Laufzeit, das Abwarten in GPUI. Ist das
    /// Fenster inzwischen zu, verfällt das Ergebnis still — es gibt niemanden
    /// mehr, dem man es zeigen könnte.
    fn im_kern<T, F>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        arbeit: F,
        fertig: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let auftrag = self.laufzeit.spawn(arbeit);
        cx.spawn_in(window, async move |dies, cx| {
            let ergebnis = auftrag.await;
            dies.update_in(cx, |dies, window, cx| {
                match ergebnis {
                    Ok(wert) => fertig(dies, wert, window, cx),
                    // Eine Panik im Kern bringt nicht das Fenster um — sie
                    // wird gezeigt wie jeder andere Fehler.
                    Err(fehler) => {
                        tracing::error!(%fehler, "Kernaufgabe abgebrochen");
                        dies.hinweis = Some(format!("Interner Fehler: {fehler}"));
                        dies.laedt = false;
                        dies.gespraech_laedt = false;
                        if let Some(maske) = dies.schreiben.as_mut() {
                            maske.laeuft = false;
                            maske.entwurf.haengt_an = false;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn konten_laden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move { kern.konten().await.map_err(|fehler| fehler.to_string()) },
            |dies, ergebnis, window, cx| match ergebnis {
                Ok(konten) => {
                    let einziges = (konten.len() == 1 && dies.gewaehltes_konto.is_none())
                        .then(|| konten[0].id.clone());
                    let keins = konten.is_empty();
                    dies.konten = konten;
                    if let Some(id) = einziges {
                        dies.konto_waehlen(id, window, cx);
                    }
                    // Ohne Konto gibt es nichts anderes zu tun.
                    if keins && dies.einstellungen.is_none() {
                        dies.einstellungen_oeffnen(None, window, cx);
                    }
                    dies.nebenkonten_abgleichen(window, cx);
                }
                // Fehler werden gezeigt, nicht verschluckt. Eine Oberfläche,
                // die bei einem Fehlschlag leer bleibt, sieht aus wie ein
                // Postfach ohne Post.
                Err(grund) => dies.hinweis = Some(grund),
            },
        );
    }

    fn konto_waehlen(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.konto_waehlen_mit(id, None, window, cx)
    }

    /// Wählt ein Konto und öffnet `ziel`, ohne Angabe den Eingang.
    fn konto_waehlen_mit(
        &mut self,
        id: String,
        ziel: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.konto_zeigen(&id);
        self.ordner_beiseite();
        if self.gewaehltes_konto.as_ref() != Some(&id) {
            // Die Ordner des alten Kontos können sichtbar bleiben; keiner
            // davon ist jetzt noch der offene.
            self.gewaehlter_ordner = klappen::zu_oeffnen(self.ordner_von(&id), ziel.as_deref());
            self.threads.clear();
            self.ablage.auswahl.clear();
        }
        self.gewaehltes_konto = Some(id.clone());
        let vorher = self.gewaehlter_ordner.clone();
        let angefragt = id.clone();
        // Treffer aus dem vorigen Konto gehören nicht zum neuen.
        self.suche_beenden(window, cx);
        // Sichtbar machen, DASS etwas läuft. Eine Ordnerliste über eine
        // langsame Leitung braucht Sekunden, und eine Oberfläche, die dabei
        // unverändert aussieht, wirkt kaputt.
        self.laedt = true;
        self.hinweis = None;
        cx.notify();

        self.im_kern(
            window,
            cx,
            async move { kern.ordner(id).await.map_err(|fehler| fehler.to_string()) },
            move |dies, ergebnis, window, cx| match ergebnis {
                // Inzwischen ein anderes Konto gewählt: Die Liste gehört in
                // die Seitenleiste, öffnen darf sie nichts mehr.
                _ if dies.gewaehltes_konto.as_ref() != Some(&angefragt) => {
                    if let Ok(ordner) = ergebnis {
                        dies.nebenkonten
                            .insert(angefragt, klappen::Nebenordner::Da(ordner));
                    }
                }
                Ok(ordner) => {
                    tracing::info!(anzahl = ordner.len(), "Ordnerliste da");
                    // Den Eingang gleich öffnen. Niemand startet ein
                    // Mailprogramm, um danach den Eingang anzuklicken. Hat
                    // während des Ladens jemand selbst einen Ordner geöffnet,
                    // bleibt es dabei.
                    let selbst_geoeffnet = dies.gewaehlter_ordner != vorher;
                    let oeffnen = (!selbst_geoeffnet)
                        .then(|| klappen::zu_oeffnen(&ordner, ziel.as_deref()))
                        .flatten();
                    dies.ordner = ordner;
                    dies.nebenkonten.remove(&angefragt);
                    if !selbst_geoeffnet {
                        dies.laedt = false;
                    }
                    if let Some(id) = oeffnen {
                        dies.gesendet_faellig = true;
                        dies.ordner_waehlen(id, window, cx);
                    } else {
                        dies.gesendet_abgleichen(window, cx);
                    }
                    dies.beobachten(window, cx);
                }
                Err(grund) => {
                    tracing::warn!(%grund, "Ordnerliste fehlgeschlagen");
                    dies.laedt = false;
                    dies.hinweis = Some(grund);
                }
            },
        );
    }

    /// „Gesendet“ einmal im Hintergrund abgleichen: Daraus kommen die
    /// eigenen Antworten eines Gesprächs. Danach hält ihn der Beobachter
    /// aktuell. Ein Fehler hier kostet nur die eigenen Antworten — er wird
    /// protokolliert, nicht gezeigt.
    fn gesendet_abgleichen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(konto)) = (self.kern.clone(), self.gewaehltes_konto.clone()) else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move { kern.gesendet_abgleichen(konto).await },
            |_dies, ergebnis, _window, _cx| {
                if let Err(fehler) = ergebnis {
                    tracing::warn!(%fehler, "Gesendet nicht abgeglichen");
                }
            },
        );
    }

    /// Den Beobachter für das gewählte Konto starten. Der alte (anderes
    /// Konto) endet, sobald er ersetzt ist.
    fn beobachten(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(konto)) = (self.kern.clone(), self.gewaehltes_konto.clone()) else {
            return;
        };
        self.beobachtung = None;
        let angefragt = konto.clone();
        self.im_kern(
            window,
            cx,
            async move { kern.beobachten(konto).await },
            move |dies, ergebnis, _window, _cx| match ergebnis {
                Ok(beobachtung) => {
                    // Inzwischen ein anderes Konto? Dann fällt diese gleich.
                    if dies.gewaehltes_konto.as_deref() == Some(angefragt.as_str()) {
                        beobachtung.ordner_zeigen(dies.gewaehlter_ordner.clone());
                        dies.beobachtung = Some(beobachtung);
                    }
                }
                Err(fehler) => tracing::warn!(%fehler, "Beobachter nicht gestartet"),
            },
        );
    }

    fn ordner_waehlen(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        if let Some(beobachtung) = &self.beobachtung {
            beobachtung.ordner_zeigen(Some(id.clone()));
        }
        // Ein anderer Ordner beginnt oben; der Bildlauf ist jetzt gemerkt
        // und fiele sonst nicht mehr mit der geleerten Liste weg.
        self.liste_bildlauf
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(0.0)));
        self.gewaehlter_ordner = Some(id.clone());
        self.threads.clear();
        self.listenwahl.neuer_ordner();
        // Wer einen Ordner anklickt, will ihn sehen, nicht die Suche.
        self.suche_beenden(window, cx);
        self.laedt = true;
        self.hinweis = None;
        cx.notify();

        // Zuerst, was schon da ist: Die Liste aus der Datenbank braucht eine
        // Millisekunde, der Abgleich mit dem Server eine Zehntelsekunde bis
        // Sekunden. Wer auf den Server wartet, bevor er etwas zeigt, macht
        // jeden Ordnerwechsel so langsam wie die Leitung.
        let aus_bestand = kern.clone();
        let anfrage = self.listenanfrage(id.clone());
        self.im_kern(
            window,
            cx,
            {
                let anfrage = anfrage.clone();
                async move { anfrage.lesen(&aus_bestand).await }
            },
            {
                let anfrage = anfrage.clone();
                move |dies, liste, _window, cx| {
                    // Inzwischen ein anderer Ordner oder Filter gewählt? Dann
                    // gehört diese Liste nicht mehr auf den Schirm.
                    if !dies.anfrage_gilt(&anfrage) {
                        return;
                    }
                    if let Ok(liste) = liste {
                        tracing::info!(
                            anzahl = liste.seite.zeilen.len(),
                            "Gesprächsliste da (Bestand)"
                        );
                        // Leer heisst hier nicht „keine Post", sondern „noch
                        // nie abgeglichen" — dann bleibt „lädt…" stehen.
                        dies.laedt = liste.seite.zeilen.is_empty();
                        dies.liste_uebernehmen(liste);
                        cx.notify();
                    }
                }
            },
        );

        // Dann abgleichen, im Hintergrund, und die Liste ein zweites Mal aus
        // der Datenbank lesen. Neue Post taucht so einfach auf.
        let abgleich_ordner = id.clone();
        let angefragt = anfrage.clone();
        self.im_kern(
            window,
            cx,
            async move {
                let abgleich = kern
                    .abgleichen(abgleich_ordner)
                    .await
                    .map_err(|f| f.to_string());
                // Ist der Abgleich gescheitert, die Liste trotzdem aus der
                // Datenbank zeigen. Was beim letzten Mal ankam, ist mehr als
                // nichts.
                let liste = anfrage.lesen(&kern).await.map_err(|f| f.to_string());
                (abgleich, liste)
            },
            move |dies, (abgleich, liste), window, cx| {
                if dies.gewaehlter_ordner.as_deref() != Some(id.as_str()) {
                    return;
                }
                match abgleich {
                    // Der Abgleich hat neue Post gebracht oder alte als
                    // gelesen gemeldet — die Zahlen an den Ordnern ziehen nach,
                    // und die Texte der neuesten Mails werden vorgeladen.
                    Ok(_) => {
                        dies.ordner_auffrischen(window, cx);
                        dies.vorladen(id.clone(), window, cx);
                    }
                    Err(grund) => {
                        tracing::warn!(%grund, "Abgleich fehlgeschlagen");
                        dies.hinweis = Some(grund);
                    }
                }
                // Erst jetzt „Gesendet“: Der Eingang ist da.
                if std::mem::take(&mut dies.gesendet_faellig) {
                    dies.gesendet_abgleichen(window, cx);
                }
                dies.laedt = false;
                match liste {
                    // Während des Abgleichs wurde gefiltert, sortiert oder
                    // weitergeblättert.
                    Ok(_)
                        if !dies.anfrage_gilt(&angefragt) || dies.anfrage_zu_kurz(&angefragt) =>
                    {
                        dies.liste_nachladen(window, cx)
                    }
                    Ok(liste) => {
                        tracing::info!(anzahl = liste.seite.zeilen.len(), "Gesprächsliste da");
                        dies.liste_uebernehmen(liste);
                    }
                    Err(grund) => {
                        tracing::warn!(%grund, "Gesprächsliste fehlgeschlagen");
                        dies.hinweis = Some(grund);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Die Texte der neuesten Mails eines Ordners im Hintergrund holen.
    /// Wer dann eine öffnet, wartet nicht auf den Server. Scheitert das, ist
    /// nichts verloren: Beim Öffnen wird ohnehin nachgeholt.
    fn vorladen(&mut self, ordner_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move { kern.vorladen(ordner_id, VORLADEN).await },
            |dies, ergebnis, window, cx| match ergebnis {
                Ok(0) => {}
                Ok(anzahl) => {
                    tracing::info!(anzahl, "Texte vorgeladen");
                    // An wen ein Entwurf von anderswo geht, steht erst in
                    // seinem Text. Ebenso das Absenderbild von Gesendetem und
                    // von Mails, deren Name beim Abgleich nicht ankam. Nicht
                    // nach der Rolle des Ordners fragen: Ohne SPECIAL-USE hat
                    // „Sent“ keine.
                    dies.liste_nachladen(window, cx);
                }
                Err(fehler) => tracing::warn!(%fehler, "Vorladen fehlgeschlagen"),
            },
        );
    }

    fn gespraech_waehlen(
        &mut self,
        thread_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ordner_id) = self.gewaehlter_ordner.clone() else {
            return;
        };
        self.gespraech_oeffnen(ordner_id, thread_id, window, cx);
    }

    /// Öffnet ein Gespräch aus einem bestimmten Ordner — für Suchtreffer,
    /// die aus jedem Ordner des Kontos kommen können.
    fn gespraech_oeffnen(
        &mut self,
        ordner_id: String,
        thread_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        // Eine offene Maske steht, wo das Gespräch erscheinen soll. Sie geht
        // in die Entwürfe; nur während des Sendens bleibt sie.
        if self.zeile_ist_maske(&thread_id) || !self.schreiben_schliessen(window, cx) {
            return;
        }
        if self.ist_entwuerfe(&ordner_id) {
            return self.entwurf_oeffnen(kern, ordner_id, thread_id, window, cx);
        }
        self.gespraech_ordner = Some(ordner_id.clone());
        self.gewaehltes_gespraech = Some(thread_id.clone());
        self.nachrichten.clear();
        self.aufgeklappt.clear();
        self.zitate_offen.clear();
        self.verlauf_offen.clear();
        self.signatur_offen.clear();
        self.buendel_offen = false;
        self.gefaltet.clear();
        self.bilder.clear();
        self.fremdbilder.clear();
        self.bilderstand_leeren();
        self.verweis_frage = None;
        self.auswahl_original = None;
        self.ziehen = None;
        self.zeiger_ziel = None;
        self.gespraech_laedt = true;
        // Was noch unterwegs ist, gehört zum vorigen Stand.
        self.gespraech_stand += 1;
        self.gespraech_nochmal = false;
        self.hinweis = None;
        cx.notify();
        tracing::info!(%thread_id, "Gespräch angefragt");

        self.im_kern(
            window,
            cx,
            async move {
                kern.gespraech(ordner_id, thread_id)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            Self::gespraech_da,
        );
    }

    fn gespraech_da(
        &mut self,
        ergebnis: Result<Vec<NachrichtAnsicht>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gespraech_laedt = false;
        match ergebnis {
            Ok(nachrichten) => {
                tracing::info!(anzahl = nachrichten.len(), "Gespräch da");
                // Die neueste und die ungelesenen Nachrichten offen, die
                // übrigen zu — es sei denn, jemand hat sie schon aufgeklappt.
                // Was man schon kennt, ist eine Zeile; was neu ist, liest
                // man (Bastian, 19.12.2026).
                self.aufgeklappt
                    .retain(|id| nachrichten.iter().any(|nachricht| &nachricht.id == id));
                if let Some(neueste) = nachrichten.last() {
                    self.aufgeklappt.insert(neueste.id.clone());
                }
                self.aufgeklappt.extend(
                    nachrichten
                        .iter()
                        .filter(|nachricht| nachricht.ungelesen)
                        .map(|nachricht| nachricht.id.clone()),
                );
                self.gefaltet = gefaltete_dokumente(&nachrichten);
                let alle: Vec<String> = nachrichten.iter().map(|n| n.id.clone()).collect();
                let ungelesene: Vec<String> = nachrichten
                    .iter()
                    .filter(|nachricht| nachricht.ungelesen)
                    .map(|nachricht| nachricht.id.clone())
                    .collect();
                self.nachrichten = nachrichten;
                self.inline_bilder_laden(&alle, window, cx);
                self.bilderstand_holen(window, cx);

                // Geöffnet heisst gelesen — aber nur, was vorher ungelesen
                // war. Sonst landet bei jedem Öffnen ein überflüssiger
                // Auftrag in der Warteschlange. Und nur, was hier ankam:
                // Kam seit der Anfrage noch etwas dazu, hat es niemand
                // gesehen.
                self.nachrichten_gelesen(ungelesene, window, cx);
                if std::mem::take(&mut self.gespraech_nochmal) {
                    self.gespraech_nachladen(window, cx);
                }
            }
            Err(grund) => {
                tracing::warn!(%grund, "Gespräch fehlgeschlagen");
                self.hinweis = Some(grund);
            }
        }
    }

    fn aktuelle_zeile(&self) -> Option<&ThreadZeile> {
        let id = self.gewaehltes_gespraech.as_deref()?;
        // Aus der Liste, wenn es aus dem gewählten Ordner stammt und dort
        // steht; sonst aus den Suchtreffern — die Liste zeigt nur die
        // neuesten Gespräche, ein Treffer kann älter sein.
        let in_liste = (self.gespraech_ordner.is_none()
            || self.gespraech_ordner == self.gewaehlter_ordner)
            .then(|| self.threads.iter().find(|zeile| zeile.thread_id == id))
            .flatten();
        in_liste
            .or_else(|| self.suchtreffer_offen().map(|treffer| &treffer.zeile))
            .or_else(|| {
                self.listenwahl
                    .ausserhalb
                    .as_ref()
                    .filter(|zeile| zeile.thread_id == id)
            })
    }

    /// Der Betreff des offenen Gesprächs. Fällt seine Zeile aus Liste und
    /// Treffern (anderswo gelöscht oder verschoben), bleibt der Text stehen
    /// — dann auch mit Überschrift.
    fn gespraechsbetreff(&self) -> Option<&str> {
        self.aktuelle_zeile()
            .map(|zeile| zeile.betreff.as_str())
            .or_else(|| self.nachrichten.last().map(|n| n.betreff.as_str()))
    }

    /// Der Suchtreffer, dessen Gespräch offen ist.
    fn suchtreffer_offen(&self) -> Option<&Suchtreffer> {
        let id = self.gewaehltes_gespraech.as_deref()?;
        let ordner = self.gespraech_ordner.as_deref()?;
        self.suchergebnis
            .as_ref()?
            .treffer
            .iter()
            .find(|treffer| treffer.zeile.thread_id == id && treffer.ordner_id == ordner)
    }

    /// Die Zeilen eines Gesprächs in Liste UND Suchtreffern — eine Flagge,
    /// die man setzt, soll an beiden Stellen sofort stimmen.
    fn zeilen_von(&mut self, ordner_id: &str, thread_id: &str) -> Vec<&mut ThreadZeile> {
        let in_liste = self.gewaehlter_ordner.as_deref() == Some(ordner_id);
        let mut zeilen: Vec<&mut ThreadZeile> = Vec::new();
        if in_liste {
            zeilen.extend(
                self.threads
                    .iter_mut()
                    .filter(|zeile| zeile.thread_id == thread_id),
            );
            zeilen.extend(
                self.listenwahl
                    .ausserhalb
                    .iter_mut()
                    .filter(|zeile| zeile.thread_id == thread_id),
            );
        }
        if let Some(ergebnis) = self.suchergebnis.as_mut() {
            zeilen.extend(
                ergebnis
                    .treffer
                    .iter_mut()
                    .filter(|treffer| {
                        treffer.ordner_id == ordner_id && treffer.zeile.thread_id == thread_id
                    })
                    .map(|treffer| &mut treffer.zeile),
            );
        }
        zeilen
    }

    /// Kern, Ordner und Gespräch — die drei braucht jede Aktion an einem
    /// geöffneten Gespräch.
    fn gespraech_bezug(&self) -> Option<(Arc<Kern>, String, String)> {
        Some((
            self.kern.clone()?,
            self.gespraech_ordner
                .clone()
                .or_else(|| self.gewaehlter_ordner.clone())?,
            self.gewaehltes_gespraech.clone()?,
        ))
    }

    fn zurueck(&mut self, cx: &mut Context<Self>) {
        self.gewaehltes_gespraech = None;
        self.gespraech_ordner = None;
        self.gespraech_laedt = false;
        self.nachrichten.clear();
        cx.notify();
    }

    /// Öffnet die Schreibmaske. Ohne Bezug eine neue Mail aus dem gewählten
    /// Konto, mit Bezug eine Antwort oder Weiterleitung auf diese Nachricht.
    fn schreiben_oeffnen(
        &mut self,
        art: Schreibart,
        bezug: Option<String>,
        an: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(kern), Some(konto_id)) = (self.kern.clone(), self.gewaehltes_konto.clone())
        else {
            self.hinweis = Some("Erst ein Postfach wählen.".to_owned());
            cx.notify();
            return;
        };
        if !self.schreiben_schliessen(window, cx) {
            return;
        }
        self.hinweis = None;
        self.im_kern(
            window,
            cx,
            async move {
                kern.schreibvorlage(konto_id, art, bezug)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            |dies, ergebnis, window, cx| match ergebnis {
                Ok(vorlage) => {
                    // Ein zweiter Klick, während die Vorlage unterwegs war.
                    if dies.schreiben_schliessen(window, cx) {
                        let konto_id = vorlage.konto_id.clone();
                        dies.schreiben = Some(Schreibmaske::aus_vorlage(vorlage, an, window, cx));
                        dies.signatur_laden(konto_id, window, cx);
                    }
                }
                Err(grund) => dies.hinweis = Some(grund),
            },
        );
    }

    /// Die Dateiauswahl des Systems, mehrere auf einmal. Gelesen wird auf
    /// der Kern-Laufzeit, nicht im Fenster: Eine große Datei von einem
    /// Netzlaufwerk soll die Oberfläche nicht einfrieren.
    fn dateien_waehlen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auswahl = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Anhängen".into()),
        });
        // Das Fenster der Auswahl gehört zu dieser Maske, nicht zur nächsten.
        let gemeint = self
            .schreiben
            .as_ref()
            .map(|maske| maske.entwurf.id.clone());
        cx.spawn_in(window, async move |dies, cx| {
            let pfade = match auswahl.await {
                Ok(Ok(Some(pfade))) => pfade,
                // Abgebrochen.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(fehler)) => {
                    tracing::warn!(%fehler, "Dateiauswahl");
                    dies.update(cx, |dies, cx| {
                        dies.hinweis = Some(format!("Die Dateiauswahl ging nicht auf: {fehler}"));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            dies.update_in(cx, |dies, window, cx| {
                let offen = dies.schreiben.as_ref().map(|maske| &maske.entwurf.id);
                if offen == gemeint.as_ref() {
                    dies.dateien_anhaengen(pfade, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn schreiben_senden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some(maske) = self.schreiben.as_mut() else {
            return;
        };
        if maske.laeuft {
            return;
        }
        if maske.entwurf.haengt_an {
            self.hinweis = Some("Die Anhänge werden noch gelesen.".to_owned());
            cx.notify();
            return;
        }
        if entwuerfe::ohne_eigenen_text(maske.art, &maske.text.read(cx).dokument().als_text())
            && maske.art != Schreibart::Weiterleiten
        {
            self.hinweis = Some("Die Nachricht ist leer.".to_owned());
            cx.notify();
            return;
        }
        let konto_id = maske.konto_id.clone();
        self.hinweis = None;
        // Gesendet wird der Entwurf. Stürzt die App dabei ab, ist er noch da.
        let Some(entwurf_id) = self.entwurf_zum_senden(cx) else {
            return;
        };
        if let Some(maske) = self.schreiben.as_mut() {
            maske.laeuft = true;
        }
        cx.notify();

        // Danach abgleichen und neu lesen: Liste UND offenes Gespräch. Sonst
        // steht die eigene Antwort zwar im Verlauf, die Liste zählt aber
        // weiter eine Nachricht zu wenig.
        let ordner = self.gewaehlter_ordner.clone();
        let gespraech = self.gewaehltes_gespraech.clone();
        let anfrage = ordner.clone().map(|id| self.listenanfrage(id));
        let angefragt = anfrage.clone();
        self.im_kern(
            window,
            cx,
            async move {
                kern.entwurf_senden(entwurf_id)
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                let (Some(ordner_id), Some(anfrage)) = (ordner, anfrage) else {
                    return Ok((None, None));
                };
                kern.abgleichen(ordner_id.clone()).await.ok();
                let liste = anfrage.lesen(&kern).await.ok();
                let verlauf = match gespraech {
                    Some(thread_id) => kern.gespraech(ordner_id, thread_id).await.ok(),
                    None => None,
                };
                Ok((liste, verlauf))
            },
            move |dies, ergebnis: Nachgeladen, window, cx| match ergebnis {
                Ok((liste, verlauf)) => {
                    tracing::info!("Mail gesendet");
                    // Die Maske erst NACH dem Erfolg schliessen. Wer sie
                    // vorher schliesst, verliert den Text, wenn der Server
                    // ablehnt.
                    dies.schreiben = None;
                    dies.hinweis = Some("Gesendet.".to_owned());
                    if let (Some(liste), Some(anfrage)) = (liste, angefragt)
                        && dies.anfrage_gilt(&anfrage)
                        && !dies.anfrage_zu_kurz(&anfrage)
                    {
                        dies.liste_uebernehmen(liste);
                    }
                    if let Some(nachrichten) = verlauf {
                        dies.gespraech_da(Ok(nachrichten), window, cx);
                    }
                    // Die Kopie des Entwurfs beim Server ist überholt.
                    dies.entwuerfe_zum_server(konto_id, window, cx);
                }
                Err(grund) => {
                    tracing::warn!(%grund, "Senden fehlgeschlagen");
                    if let Some(maske) = dies.schreiben.as_mut() {
                        maske.laeuft = false;
                    }
                    // Was währenddessen getippt wurde, ist noch ungesichert.
                    dies.nach_gescheitertem_senden(window, cx);
                    dies.hinweis = Some(grund);
                }
            },
        );
    }

    /// Einzelne Nachrichten des offenen Gesprächs als gelesen merken. Das
    /// Gespräch selbst bleibt ungelesen, solange noch eine es ist.
    fn nachrichten_gelesen(
        &mut self,
        nachricht_ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if nachricht_ids.is_empty() {
            return;
        }
        let Some((kern, ordner_id, thread_id)) = self.gespraech_bezug() else {
            return;
        };
        for nachricht in &mut self.nachrichten {
            if nachricht_ids.contains(&nachricht.id) {
                nachricht.ungelesen = false;
            }
        }
        let noch_ungelesen = self.nachrichten.iter().any(|n| n.ungelesen);
        for zeile in self.zeilen_von(&ordner_id, &thread_id) {
            zeile.ungelesen = noch_ungelesen;
        }
        self.gespraech_stand += 1;
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                kern.nachrichten_gelesen_setzen(ordner_id, thread_id, nachricht_ids, true)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            Self::gelesen_gesetzt,
        );
    }

    /// Wie `flagge_gesetzt` — und das offene Gespräch noch einmal lesen:
    /// Ein Nachladen, das sich mit der Flagge überschnitt, wurde verworfen.
    fn gelesen_gesetzt(
        &mut self,
        ergebnis: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flagge_gesetzt(ergebnis, window, cx);
        self.gespraech_nachladen(window, cx);
    }

    fn gelesen_setzen(&mut self, gelesen: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kern, ordner_id, thread_id)) = self.gespraech_bezug() else {
            return;
        };
        for nachricht in &mut self.nachrichten {
            nachricht.ungelesen = !gelesen;
        }
        self.gespraech_stand += 1;
        // Die Liste gleich mitziehen, damit der Punkt sofort umspringt — der
        // Kern hat lokal schon geschrieben.
        for zeile in self.zeilen_von(&ordner_id, &thread_id) {
            zeile.ungelesen = !gelesen;
        }
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                kern.gelesen_setzen(ordner_id, thread_id, gelesen)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            Self::gelesen_gesetzt,
        );
    }

    fn markieren(&mut self, markiert: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kern, ordner_id, thread_id)) = self.gespraech_bezug() else {
            return;
        };
        for zeile in self.zeilen_von(&ordner_id, &thread_id) {
            zeile.markiert = markiert;
        }
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                kern.markieren(ordner_id, thread_id, markiert)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            Self::flagge_gesetzt,
        );
    }

    fn flagge_gesetzt(
        &mut self,
        ergebnis: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ergebnis {
            // Gelesen oder nicht ändert die Zahl an den Ordnern.
            Ok(()) => self.ordner_auffrischen(window, cx),
            Err(grund) => {
                tracing::warn!(%grund, "Flagge nicht gesetzt");
                self.hinweis = Some(grund);
            }
        }
    }

    /// Die Zahlen an den Ordnern nachziehen — aus der eigenen Datenbank,
    /// nicht vom Server. Die Ordnerliste selbst bleibt, wie sie ist.
    fn ordner_auffrischen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(konto) = self.gewaehltes_konto.clone() {
            self.zahlen_auffrischen(konto, window, cx);
        }
    }

    fn zahlen_auffrischen(&mut self, konto: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let angefragt = konto.clone();
        self.im_kern(
            window,
            cx,
            async move { kern.ungelesen_zaehlen(konto).await },
            move |dies, ergebnis, _window, cx| {
                if let Ok(je_ordner) = ergebnis {
                    dies.zahlen_setzen(&angefragt, &je_ordner);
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
    fn verweis_geklickt(
        &mut self,
        ziel: String,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let klein = ziel.trim().to_ascii_lowercase();
        if let Some(adresse) = klein.strip_prefix("mailto:").map(|_| &ziel.trim()[7..]) {
            let adresse = adresse.split('?').next().unwrap_or_default().to_owned();
            self.schreiben_oeffnen(Schreibart::Neu, None, Some(adresse), window, cx);
        } else if klein.starts_with("https://") || klein.starts_with("http://") {
            self.verweis_frage = Some(verweis::Rueckfrage::neu(ziel, text.as_deref()));
            // Damit Esc die Rückfrage schliesst.
            window.focus(&self.fokus, cx);
        } else {
            self.hinweis = Some(format!("„{ziel}“ wird nicht geöffnet."));
        }
        cx.notify();
    }

    /// Eine Karte auf- oder zuklappen. Aufgeklappt heisst gelesen — nur
    /// diese Nachricht, nicht die anderen neuen daneben.
    fn aufklappen(&mut self, nachricht_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.aufgeklappt.remove(&nachricht_id) {
            self.aufgeklappt.insert(nachricht_id.clone());
            let ungelesen = self
                .nachrichten
                .iter()
                .any(|nachricht| nachricht.id == nachricht_id && nachricht.ungelesen);
            if ungelesen {
                self.nachrichten_gelesen(vec![nachricht_id], window, cx);
            }
        }
        cx.notify();
    }

    /// Zeigt oder verbirgt den zitierten Verlauf einer Nachricht.
    fn verlauf_umschalten(&mut self, nachricht_id: String, cx: &mut Context<Self>) {
        if !self.verlauf_offen.remove(&nachricht_id) {
            self.verlauf_offen.insert(nachricht_id.clone());
        }
        self.neu_zeichnen(&nachricht_id);
        cx.notify();
    }

    /// Zeigt die wiederholte Signatur ganz oder wieder als eine Zeile.
    fn signatur_umschalten(&mut self, nachricht_id: String, cx: &mut Context<Self>) {
        if !self.signatur_offen.remove(&nachricht_id) {
            self.signatur_offen.insert(nachricht_id.clone());
        }
        self.neu_zeichnen(&nachricht_id);
        cx.notify();
    }

    /// Die Originalansicht beim nächsten Zeichnen neu anfordern — mit der
    /// Fassung, die dann gilt.
    fn neu_zeichnen(&mut self, nachricht_id: &str) {
        if let Some(original) = self.originale.get_mut(nachricht_id) {
            original.angefordert = (0.0, 0.0, 0, false);
        }
    }

    /// Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
    /// wiederholte Signatur — je nachdem, was aufgeklappt ist. `None`: alles.
    fn fassung<'a>(&self, nachricht: &'a NachrichtAnsicht) -> Option<&'a str> {
        let faltung = nachricht.faltung.as_ref()?;
        if self.verlauf_offen.contains(&nachricht.id) {
            return None;
        }
        faltung
            .ohne_signatur
            .as_deref()
            .filter(|_| !self.signatur_offen.contains(&nachricht.id))
            .or(faltung.ohne_verlauf.as_deref())
    }

    /// Dasselbe als Dokument für die schlichte Ansicht.
    fn fassung_dokument(&self, nachricht: &NachrichtAnsicht) -> Option<&Dokument> {
        let faltung = nachricht.faltung.as_ref()?;
        if self.verlauf_offen.contains(&nachricht.id) {
            return None;
        }
        let (ohne_verlauf, ohne_signatur) = self.gefaltet.get(&nachricht.id)?;
        ohne_signatur
            .as_ref()
            .filter(|_| {
                faltung.ohne_signatur.is_some() && !self.signatur_offen.contains(&nachricht.id)
            })
            .or(ohne_verlauf.as_ref())
    }

    fn zitate_umschalten(&mut self, nachricht_id: String, cx: &mut Context<Self>) {
        if !self.zitate_offen.remove(&nachricht_id) {
            self.zitate_offen.insert(nachricht_id);
        }
        cx.notify();
    }

    /// Ein Bild holen: `cid:` aus der Mail, alles andere vom fremden Server.
    fn bild_laden(
        &mut self,
        nachricht_id: String,
        quelle: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let schluessel = (nachricht_id.clone(), quelle.clone());
        if self.bilder.contains_key(&schluessel) {
            return;
        }
        self.im_kern(
            window,
            cx,
            async move {
                if quelle.starts_with("cid:") {
                    kern.inline_bild(nachricht_id, quelle).await
                } else {
                    kern.fremdes_bild(quelle).await
                }
                .map_err(|fehler| fehler.to_string())
            },
            move |dies, ergebnis, _window, _cx| match ergebnis {
                Ok(inhalt) => match bildformat(&inhalt.medientyp) {
                    Some(format) => {
                        dies.bilder.insert(
                            schluessel,
                            Arc::new(Image::from_bytes(format, inhalt.inhalt)),
                        );
                    }
                    None => tracing::debug!(typ = %inhalt.medientyp, "Bildformat unbekannt"),
                },
                Err(grund) => tracing::warn!(%grund, "Bild nicht ladbar"),
            },
        );
    }

    /// Fremde Bildadressen einer Nachricht: die aus dem flachen Dokument
    /// und die, nach denen die Originalansicht gefragt hat (dort kommen
    /// Hintergrundbilder aus CSS dazu, die das Dokument nicht kennt).
    fn fremde_bildquellen(&self, nachricht: &NachrichtAnsicht) -> Vec<String> {
        let mut quellen: Vec<String> = bildquellen(nachricht)
            .into_iter()
            .filter(|quelle| aus_dem_netz(quelle))
            .collect();
        if let Some(gezeichnet) = self
            .originale
            .get(&nachricht.id)
            .and_then(|original| original.gezeichnet.as_ref())
        {
            for quelle in &gezeichnet.fehlende {
                if aus_dem_netz(quelle) && !quellen.contains(quelle) {
                    quellen.push(quelle.clone());
                }
            }
        }
        quellen
    }

    /// Die Originalansicht für eine Breite anfordern — aus dem Messen der
    /// Fläche heraus, also bei jeder Breitenänderung des Fensters.
    fn original_anfordern(
        &mut self,
        nachricht_id: String,
        breite: f32,
        skala: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(html) = self.nachrichten.iter().find_map(|nachricht| {
            match (&nachricht.koerper, nachricht.id == nachricht_id) {
                (mail_core::Koerper::Html { html, .. }, true) => {
                    Some(self.fassung(nachricht).unwrap_or(html).to_owned())
                }
                _ => None,
            }
        }) else {
            return;
        };

        // Originale von Nachrichten, die nicht mehr offen sind, freigeben —
        // ein Newsletter belegt schnell zweistellige Megabyte an Pixeln.
        let offen: HashSet<&str> = self.nachrichten.iter().map(|n| n.id.as_str()).collect();
        let weg: Vec<String> = self
            .originale
            .keys()
            .filter(|id| !offen.contains(id.as_str()))
            .cloned()
            .collect();
        for id in weg {
            if let Some(original) = self.originale.remove(&id) {
                bilder_freigeben(original.gezeichnet, window, cx);
            }
            self.zeichner.vergessen(id);
        }

        // Nur Bilder, die schon geladen sind: `cid:` immer, fremde nur nach
        // Zustimmung — ins `bilder`-Fach kommen sie ohnehin nur dann.
        let bilder: HashMap<String, Arc<Vec<u8>>> = self
            .bilder
            .iter()
            .filter(|((id, _), _)| *id == nachricht_id)
            .map(|((_, quelle), bild)| (quelle.clone(), Arc::new(bild.bytes.clone())))
            .collect();
        let dunkel = cx.theme().is_dark();
        let schluessel = (breite, skala, bilder.len(), dunkel);
        let original = self
            .originale
            .entry(nachricht_id.clone())
            .or_insert_with(|| Original {
                angefordert: (0.0, 0.0, 0, false),
                seit: Instant::now(),
                gezeichnet: None,
                flaeche: Default::default(),
                versucht: HashSet::new(),
                zeiger: Default::default(),
                rolle: ScrollHandle::new(),
            });
        if original.angefordert == schluessel {
            return;
        }
        original.angefordert = schluessel;
        let seit = original.seit;

        let empfang = self.zeichner.zeichnen(
            nachricht_id.clone(),
            original_auftrag(html, breite, skala, bilder, dunkel, &self.mailschrift),
        );
        cx.spawn_in(window, async move |dies, cx| {
            // Abgebrochen heisst: ein neuerer Auftrag hat diesen überholt.
            let Ok(darstellung) = empfang.await else {
                return;
            };
            let dauer = darstellung.dauer;
            let skala = darstellung.skala;
            let grund = darstellung.kacheln.last().and_then(|kachel| {
                let stelle = (kachel.hoehe.checked_sub(1)? * kachel.breite * 4) as usize;
                let farbe = kachel.rgba.get(stelle..stelle + 3)?;
                Some(u32::from_be_bytes([0, farbe[0], farbe[1], farbe[2]]))
            });
            let kacheln = cx
                .background_spawn(async move {
                    darstellung
                        .kacheln
                        .into_iter()
                        .map(|kachel| {
                            let bild = kachelbild(&kachel);
                            (
                                kachel.oben as f32 / skala,
                                kachel.breite as f32 / skala,
                                kachel.hoehe as f32 / skala,
                                bild,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let gezeichnet = Gezeichnet {
                hoehe: darstellung.hoehe,
                breite: darstellung.breite,
                kacheln,
                fehlende: darstellung.fehlende,
                grund,
            };
            dies.update_in(cx, |dies, window, cx| {
                dies.original_fertig(nachricht_id, gezeichnet, dauer, seit, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn original_fertig(
        &mut self,
        nachricht_id: String,
        gezeichnet: Gezeichnet,
        dauer: std::time::Duration,
        seit: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(original) = self.originale.get_mut(&nachricht_id) else {
            bilder_freigeben(Some(gezeichnet), window, cx);
            return;
        };
        let erstes_mal = original.gezeichnet.is_none();
        let fehlende = gezeichnet.fehlende.clone();
        let alt = original.gezeichnet.replace(gezeichnet);
        bilder_freigeben(alt, window, cx);
        tracing::info!(
            target: "rustymail::original",
            nachricht = %nachricht_id,
            zeichnen_ms = dauer.as_millis() as u64,
            seit_anforderung_ms = seit.elapsed().as_millis() as u64,
            erstes_mal,
            "Originalansicht gezeichnet"
        );

        // Was das HTML wollte und wir haben dürfen: `cid:` aus der Mail,
        // fremde nur, wenn sie für diese Nachricht erlaubt wurden.
        let erlaubt = self.fremdbilder.contains(&nachricht_id);
        let mut holen = Vec::new();
        for quelle in fehlende {
            let fremd = !quelle.starts_with("cid:");
            // `blob:`, `file:`, relative Pfade: Das lädt niemand, auch nach
            // Zustimmung nicht — der Rahmen bleibt (#11546).
            if fremd && !aus_dem_netz(&quelle) {
                continue;
            }
            if (!fremd || erlaubt) && original.versucht.insert(quelle.clone()) {
                holen.push(quelle);
            }
        }
        for quelle in holen {
            self.bild_laden(nachricht_id.clone(), quelle, window, cx);
        }
        cx.notify();
    }

    fn fremdbilder_erlauben(
        &mut self,
        nachricht_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fremdbilder.insert(nachricht_id.clone());
        let quellen: Vec<String> = self
            .nachrichten
            .iter()
            .find(|nachricht| nachricht.id == nachricht_id)
            .map(|nachricht| self.fremde_bildquellen(nachricht))
            .unwrap_or_default();
        if let Some(original) = self.originale.get_mut(&nachricht_id) {
            original.versucht.extend(quellen.iter().cloned());
        }
        for quelle in quellen {
            self.bild_laden(nachricht_id.clone(), quelle, window, cx);
        }
        cx.notify();
    }

    /// Öffnen legt den Anhang in den Zwischenspeicher und übergibt ihn dem
    /// System; Speichern legt ihn in den Download-Ordner.
    fn anhang_holen(
        &mut self,
        anhang: AnhangAnsicht,
        speichern: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let ordner = if speichern {
            downloadordner()
        } else {
            zwischenspeicher().join(ordnername(&anhang.id))
        };
        self.im_kern(
            window,
            cx,
            async move {
                let inhalt = kern
                    .anhang(anhang.id)
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                std::fs::create_dir_all(&ordner).map_err(|fehler| fehler.to_string())?;
                let ziel = if speichern {
                    freier_name(&ordner, &inhalt.dateiname)
                } else {
                    ordner.join(&inhalt.dateiname)
                };
                std::fs::write(&ziel, &inhalt.inhalt).map_err(|fehler| fehler.to_string())?;
                Ok::<PathBuf, String>(ziel)
            },
            move |dies, ergebnis, _window, cx| match ergebnis {
                Ok(ziel) => {
                    if speichern {
                        dies.hinweis = Some(format!("Gespeichert: {}", ziel.display()));
                    } else {
                        cx.open_with_system(&ziel);
                    }
                }
                Err(grund) => dies.hinweis = Some(grund),
            },
        );
    }

    /// Öffnet die Einstellungen — für ein Konto oder, mit `None`, für ein
    /// neues.
    fn einstellungen_oeffnen(
        &mut self,
        konto_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Wird gerade gesendet, bleibt die Maske dahinter stehen.
        self.schreiben_schliessen(window, cx);
        self.einstellungen = Some(Einstellungen::neu(konto_id.clone()));
        self.schriftauswahl_anlegen(window, cx);
        self.bilderfreigaben_lesen(window, cx);
        self.signaturformular.leeren(window, cx);
        let Some(konto_id) = konto_id else {
            self.felder.leeren(window, cx);
            cx.notify();
            return;
        };
        self.signatur_laden(konto_id.clone(), window, cx);
        let Some(kern) = self.kern.clone() else {
            return;
        };
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                kern.konto_einstellungen(konto_id)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            |dies, ergebnis, window, cx| {
                let Some(einstellungen) = dies.einstellungen.as_mut() else {
                    return;
                };
                einstellungen.laedt = false;
                match ergebnis {
                    Ok(konto) => {
                        // Inzwischen ein anderes Konto gewählt? Dann gehört
                        // die Antwort nicht mehr in dieses Formular.
                        if einstellungen.konto_id.as_deref() != Some(konto.id.as_str()) {
                            return;
                        }
                        einstellungen.protokoll = konto.protokoll;
                        einstellungen.verschluesselung = konto.verbindung.verschluesselung;
                        einstellungen.anmeldeart = konto.verbindung.anmeldeart;
                        einstellungen.anbieter = konto.verbindung.anbieter;
                        dies.felder.fuellen(&konto, window, cx);
                    }
                    Err(grund) => einstellungen.hinweis = Some(grund),
                }
            },
        );
    }

    fn einstellungen_schliessen(&mut self, cx: &mut Context<Self>) {
        self.einstellungen = None;
        cx.notify();
    }

    /// IMAP oder JMAP. Steht im Portfeld noch der Standardport des anderen
    /// Protokolls, wird er mitgetauscht — einen eigenen Port lässt das
    /// Umschalten stehen.
    fn protokoll_waehlen(
        &mut self,
        protokoll: Protokoll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(einstellungen) = self.einstellungen.as_mut() else {
            return;
        };
        let vorher = Formular::vorgabeport(einstellungen.protokoll).to_string();
        einstellungen.protokoll = protokoll;
        einstellungen.pruefung = None;
        let port = self.felder.port.read(cx).value().trim().to_owned();
        if port.is_empty() || port == vorher {
            let neu = Formular::vorgabeport(protokoll).to_string();
            self.felder
                .port
                .update(cx, |feld, cx| feld.set_value(neu, window, cx));
        }
        cx.notify();
    }

    /// TLS oder STARTTLS beim Lesen. Steht im Portfeld noch der übliche
    /// Port der anderen Art (993 / 143), wird er mitgetauscht — einen
    /// eigenen Port lässt die Wahl stehen.
    fn verschluesselung_waehlen(
        &mut self,
        verschluesselung: Verschluesselung,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(einstellungen) = self.einstellungen.as_mut() else {
            return;
        };
        einstellungen.verschluesselung = verschluesselung;
        einstellungen.pruefung = None;
        let port = self.felder.port.read(cx).value().trim().to_owned();
        if port.is_empty() || port == "993" || port == "143" {
            let neu = match verschluesselung {
                Verschluesselung::Tls => "993",
                Verschluesselung::Starttls => "143",
            };
            self.felder
                .port
                .update(cx, |feld, cx| feld.set_value(neu, window, cx));
        }
        cx.notify();
    }

    fn einstellungen_entwurf(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(Kontoentwurf, Option<String>)> {
        let einstellungen = self.einstellungen.as_mut()?;
        if einstellungen.laedt {
            return None;
        }
        match self
            .felder
            .lesen(einstellungen.protokoll, einstellungen.verschluesselung, cx)
            .zu_entwurf(einstellungen.anmeldeart)
        {
            Ok(mut entwurf) => {
                entwurf.verbindung.anbieter = einstellungen.anbieter;
                Some((entwurf, einstellungen.konto_id.clone()))
            }
            Err(grund) => {
                einstellungen.hinweis = Some(grund);
                cx.notify();
                None
            }
        }
    }

    /// Prüft, was im Formular steht — vor dem Speichern. Bei einem
    /// bestehenden Konto gilt ein leeres Passwortfeld als „das gespeicherte".
    fn einstellungen_pruefen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some((entwurf, konto_id)) = self.einstellungen_entwurf(cx) else {
            return;
        };
        if let Some(einstellungen) = self.einstellungen.as_mut() {
            einstellungen.pruefung_laeuft = true;
            einstellungen.pruefung = None;
            einstellungen.hinweis = None;
        }
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                kern.entwurf_pruefen(entwurf, konto_id)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            |dies, ergebnis, _window, _cx| {
                let Some(einstellungen) = dies.einstellungen.as_mut() else {
                    return;
                };
                einstellungen.pruefung_laeuft = false;
                match ergebnis {
                    Ok(gesundheit) => einstellungen.pruefung = Some(gesundheit),
                    Err(grund) => einstellungen.hinweis = Some(grund),
                }
            },
        );
    }

    fn einstellungen_speichern(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some((entwurf, konto_id)) = self.einstellungen_entwurf(cx) else {
            return;
        };
        if konto_id.is_none() && entwurf.geheimnis.is_empty() {
            if let Some(einstellungen) = self.einstellungen.as_mut() {
                einstellungen.hinweis = Some("Ohne Passwort geht es nicht.".to_owned());
            }
            cx.notify();
            return;
        }
        if let Some(einstellungen) = self.einstellungen.as_mut() {
            einstellungen.laeuft = true;
            einstellungen.hinweis = None;
        }
        cx.notify();
        let signatur = self.felder.signatur.read(cx).value().to_string();
        let signaturart = self.signaturformular.art;
        let (signatur_dokument, signatur_bilder) = self.signaturformular.zum_speichern(cx);
        let formatiert = self.signaturformular.formatiert;

        self.im_kern(
            window,
            cx,
            async move {
                let id = match konto_id {
                    None => kern.konto_anlegen(entwurf).await,
                    Some(konto_id) => {
                        let aenderung = Kontoaenderung {
                            beschriftung: entwurf.beschriftung,
                            adresse: entwurf.adresse,
                            absendername: entwurf.absendername,
                            protokoll: entwurf.protokoll,
                            verbindung: entwurf.verbindung,
                            geheimnis: (!entwurf.geheimnis.is_empty()).then_some(entwurf.geheimnis),
                        };
                        kern.konto_bearbeiten(konto_id.clone(), aenderung)
                            .await
                            .map(|()| konto_id)
                    }
                }
                .map_err(|fehler| fehler.to_string())?;
                kern.signatur_setzen(id.clone(), Some(signatur))
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                // Die Klartext-Signatur bleibt in jedem Fall gespeichert;
                // welche gilt, entscheidet die Art.
                match signaturart {
                    mail_core::Signaturart::Html => kern
                        .signatur_dokument_setzen(id.clone(), signatur_dokument, signatur_bilder)
                        .await
                        .map(drop),
                    mail_core::Signaturart::Text => kern
                        .signatur_art_setzen(id.clone(), mail_core::Signaturart::Text)
                        .await
                        .map(drop),
                }
                .map_err(|fehler| fehler.to_string())?;
                kern.schreibweise_setzen(id.clone(), formatiert)
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                // Gleich prüfen und das Ergebnis merken: Sonst stünde ein
                // eben erfolgreich geprüftes Konto als „nicht geprüft" da.
                let gesundheit = kern
                    .verbindung_pruefen(id.clone())
                    .await
                    .map_err(|fehler| fehler.to_string())?;
                Ok::<_, String>((id, gesundheit))
            },
            |dies, ergebnis, window, cx| {
                let Some(einstellungen) = dies.einstellungen.as_mut() else {
                    return;
                };
                einstellungen.laeuft = false;
                match ergebnis {
                    Ok((id, gesundheit)) => {
                        einstellungen.pruefung = Some(gesundheit);
                        let war_neu = einstellungen.konto_id.is_none();
                        einstellungen.konto_id = Some(id.clone());
                        einstellungen.hinweis =
                            Some(if war_neu { "Angelegt." } else { "Gespeichert." }.to_owned());
                        // Das Passwort liegt jetzt im Tresor und hat im Feld
                        // nichts mehr verloren.
                        dies.felder
                            .passwort
                            .update(cx, |feld, cx| feld.set_value("", window, cx));
                        // Der Server kann ein anderer sein.
                        dies.nebenkonten.remove(&id);
                        dies.konten_laden(window, cx);
                        dies.signatur_laden(id.clone(), window, cx);
                        // Neues Konto oder das offene: Ordner neu lesen. Der
                        // Server kann sich geändert haben.
                        if war_neu || dies.gewaehltes_konto.as_deref() == Some(id.as_str()) {
                            dies.gewaehltes_gespraech = None;
                            dies.threads.clear();
                            dies.konto_waehlen(id, window, cx);
                        }
                    }
                    Err(grund) => einstellungen.hinweis = Some(grund),
                }
            },
        );
    }

    fn entfernen(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move {
                kern.konto_entfernen(id)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            |dies, ergebnis, window, cx| match ergebnis {
                Ok(()) => {
                    dies.gewaehltes_konto = None;
                    dies.gewaehlter_ordner = None;
                    dies.gewaehltes_gespraech = None;
                    dies.ordner.clear();
                    dies.threads.clear();
                    dies.nachrichten.clear();
                    dies.einstellungen = None;
                    dies.hinweis = Some("Konto entfernt.".to_owned());
                    dies.konten_laden(window, cx);
                }
                Err(grund) => {
                    if let Some(einstellungen) = dies.einstellungen.as_mut() {
                        einstellungen.hinweis = Some(grund);
                    }
                }
            },
        );
    }
}

impl Render for Postfach {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .track_focus(&self.fokus)
            .key_context("Postfach")
            .on_action(
                cx.listener(|dies, _: &SucheOeffnen, window, cx| dies.suche_oeffnen(window, cx)),
            )
            .on_action(cx.listener(|dies, _: &Escape, window, cx| {
                // Zuerst schliesst Esc die Rückfrage vor einem Verweis.
                if dies.verweis_frage.take().is_some() {
                    cx.notify();
                } else if dies.einstellungen.is_none() && dies.vorschlag_schliessen(cx) {
                } else if dies.suchergebnis.is_none() && dies.listenwahl.gefiltert() {
                    dies.filtern(Default::default(), window, cx);
                } else {
                    dies.suche_beenden(window, cx)
                }
            }))
            .on_action(
                cx.listener(|dies, _: &gpui_kit::base::input::Copy, window, cx| {
                    dies.kopieren_aktion(window, cx)
                }),
            )
            .on_action(
                cx.listener(|dies, _: &Rueckgaengig, window, cx| dies.rueckgaengig(window, cx)),
            )
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.spalte_konten(cx))
            .when(self.einstellungen.is_some(), |zeile| {
                zeile.child(self.spalte_einstellungen(cx))
            })
            .when(self.einstellungen.is_none(), |zeile| {
                if self.vorschlaege.offen {
                    return zeile
                        .child(self.spalte_vorschlaege(cx))
                        .child(self.spalte_vorschlag(cx));
                }
                zeile
                    .child(self.spalte_gespraeche(cx))
                    .child(if self.schreiben.is_some() {
                        self.spalte_schreiben(cx).into_any_element()
                    } else if self.gewaehltes_gespraech.is_some() {
                        self.spalte_gespraech(window, cx).into_any_element()
                    } else {
                        self.spalte_leer(cx).into_any_element()
                    })
            })
    }
}

impl Postfach {
    /// Die Seitenleiste: oben „Neue E-Mail", darunter je Konto seine
    /// Ordner, unten die Einstellungen. Systemordner zuerst und in fester
    /// Reihenfolge — ein Posteingang, der je nach Anbieter mal oben und mal
    /// zwischen „Junk" und „Archiv" steht, muss man jedes Mal suchen.
    fn spalte_konten(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let offen = self.einstellungen.is_some();
        // Dann steht rechts kein Ordner, und keiner ist hervorgehoben.
        let ohne_ordner = offen || self.vorschlaege.offen;
        let mut liste = v_flex()
            .gap_4()
            .px_2()
            .pb_3()
            .children(self.vorschlaege_eintrag(cx));

        if self.konten.is_empty() {
            liste = liste.child(
                div()
                    .px_2()
                    .child(leise("Noch kein Konto eingerichtet.", cx)),
            );
        }

        for (nummer, konto) in self.konten.iter().enumerate() {
            let gewaehlt = self.gewaehltes_konto.as_deref() == Some(konto.id.as_str());
            let id = konto.id.clone();
            let anmelden = matches!(konto.gesundheit, Gesundheit::AnmeldungNoetig { .. });
            let kaputt = anmelden || matches!(konto.gesundheit, Gesundheit::Kaputt { .. });

            let aufgeklappt = self.klappen.offen(&konto.id);
            // Sein offener Ordner ist nicht zu sehen: Dann zeigt der Kopf,
            // in welchem Konto man ist.
            let hier = gewaehlt && !aufgeklappt && !ohne_ordner;
            let ungelesen = if aufgeklappt {
                0
            } else {
                self.konto_ungelesen(&konto.id)
            };
            let klappknopf = self.klappknopf(nummer, konto, cx);
            let theme = cx.theme();

            let kopf = h_flex()
                .id(("konto", nummer))
                .h(px(26.0))
                .pl_1()
                .pr_2()
                .gap_1p5()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .when(hier, |kopf| kopf.bg(theme.list_active))
                .when(!hier, |kopf| kopf.hover(|stil| stil.bg(theme.list_hover)))
                .child(klappknopf)
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if hier {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .child(konto.beschriftung.clone()),
                )
                .when(ungelesen > 0, |kopf| {
                    kopf.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if hier {
                                theme.foreground
                            } else {
                                farbschema::zahl_ungelesen(theme)
                            })
                            .child(ungelesen.to_string()),
                    )
                })
                .when(kaputt, |kopf| {
                    kopf.child(
                        Icon::new(Symbol::TriangleAlert)
                            .xsmall()
                            .text_color(theme.warning),
                    )
                })
                .on_click(cx.listener(move |dies, _, window, cx| {
                    if dies.einstellungen.is_some() {
                        dies.einstellungen_oeffnen(Some(id.clone()), window, cx);
                    }
                    dies.vorschlaege.offen = false;
                    dies.konto_klappen(&id, true, window, cx);
                    dies.konto_waehlen(id.clone(), window, cx)
                }));

            let mut gruppe = v_flex().gap_px().child(kopf);
            if anmelden {
                // Das Konto steht still, bis jemand etwas tut — das gehört
                // dorthin, wo man hinsieht, nicht nur in die Einstellungen.
                let id = konto.id.clone();
                gruppe = gruppe.child(
                    h_flex().px_2().pb_1().child(
                        Button::new(("neu-anmelden", nummer))
                            .outline()
                            .xsmall()
                            .label("Neu anmelden")
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                dies.einstellungen_oeffnen(Some(id.clone()), window, cx)
                            })),
                    ),
                );
            }

            if aufgeklappt {
                if let Some(text) = self.ordner_ersatztext(&konto.id) {
                    gruppe = gruppe.child(div().px_2().py_1().child(leise(text, cx)));
                }
                let mut reihe: Vec<&OrdnerAnsicht> = self.ordner_von(&konto.id).iter().collect();
                reihe.sort_by(|a, b| {
                    ordner_rang(&a.rolle)
                        .cmp(&ordner_rang(&b.rolle))
                        .then_with(|| {
                            a.beschriftung
                                .to_lowercase()
                                .cmp(&b.beschriftung.to_lowercase())
                        })
                });
                for ordner in reihe {
                    let ordner_offen = !ohne_ordner
                        && self.gewaehlter_ordner.as_deref() == Some(ordner.id.as_str());
                    // Entwürfe zählt man, gelesen oder nicht; überall sonst
                    // zählt, was noch keiner angesehen hat.
                    let zahl = match ordner.rolle {
                        Ordnerrolle::Entwuerfe => ordner.gesamt,
                        Ordnerrolle::Gesendet | Ordnerrolle::Papierkorb => 0,
                        _ => ordner.ungelesen,
                    };
                    let (konto_id, id) = (konto.id.clone(), ordner.id.clone());
                    let zeile = self.seitenzeile(
                        ElementId::from(SharedString::from(format!("ordner-{id}"))),
                        ordner_symbol(&ordner.rolle),
                        ordner_anzeigename(ordner),
                        zahl,
                        ordner_offen,
                        cx,
                    );
                    gruppe = gruppe.child(self.ablageort(zeile, ordner, cx).on_click(cx.listener(
                        move |dies, _, window, cx| {
                            dies.ordner_angeklickt(konto_id.clone(), id.clone(), window, cx)
                        },
                    )));
                }
            }
            liste = liste.child(gruppe);
        }

        let einstellungen = self
            .seitenzeile(
                ElementId::from("einstellungen"),
                Symbol::Settings,
                "Einstellungen".to_owned(),
                0,
                offen,
                cx,
            )
            .on_click(cx.listener(move |dies, _, window, cx| {
                if offen {
                    dies.einstellungen_schliessen(cx);
                } else {
                    let konto = dies.gewaehltes_konto.clone();
                    dies.einstellungen_oeffnen(konto, window, cx);
                }
            }));

        let neu = Button::new("neue-mail")
            .primary()
            .w_full()
            .icon(Symbol::SquarePen)
            .label("Neue E-Mail")
            .disabled(self.gewaehltes_konto.is_none())
            .on_click(cx.listener(|dies, _, window, cx| {
                if dies.einstellungen.is_some() {
                    dies.einstellungen_schliessen(cx);
                }
                dies.vorschlaege.offen = false;
                dies.schreiben_oeffnen(Schreibart::Neu, None, None, window, cx)
            }));

        v_flex()
            .w(px(232.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(div().p_3().child(neu))
            .child(
                div()
                    .id("spalte-konten")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(liste),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(einstellungen),
            )
    }

    /// Eine Zeile der Seitenleiste: Symbol, Name, rechts die Zahl.
    fn seitenzeile(
        &self,
        id: ElementId,
        symbol: Symbol,
        name: String,
        zahl: u32,
        gewaehlt: bool,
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
            .when(gewaehlt, |zeile| {
                zeile.bg(theme.list_active).text_color(theme.foreground)
            })
            .when(!gewaehlt, |zeile| {
                zeile.hover(|stil| stil.bg(theme.list_hover))
            })
            .child(Icon::new(symbol).small().text_color(if gewaehlt {
                farbschema::akzentschrift(theme)
            } else {
                theme.muted_foreground
            }))
            .child(div().flex_1().truncate().child(name))
            .when(zahl > 0, |zeile| {
                zeile.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if gewaehlt {
                            theme.foreground
                        } else {
                            farbschema::zahl_ungelesen(theme)
                        })
                        .child(zahl.to_string()),
                )
            })
    }

    /// Die Gesprächsliste. Hier entscheidet sich, ob die App schnell ist: Ein
    /// Ordner mit 40.000 Nachrichten darf keine 40.000 Zeilen bauen, sondern
    /// nur die sichtbaren. `uniform_list` tut genau das — alle Zeilen sind
    /// gleich hoch, also rechnet die Liste aus der Bildlaufposition aus,
    /// welche zu bauen sind.
    fn spalte_gespraeche(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ordner = self
            .gewaehlter_ordner
            .as_deref()
            .and_then(|id| self.ordner.iter().find(|ordner| ordner.id == id));
        let titel = ordner.map(ordner_anzeigename).unwrap_or_default();
        let ungelesen = ordner.map(|ordner| ordner.ungelesen).unwrap_or(0);

        let kopf = h_flex()
            .h(px(KOPFHOEHE))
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
                    .child(titel),
            )
            .when(ungelesen > 0, |kopf| {
                kopf.child(
                    leise(format!("{ungelesen} ungelesen"), cx)
                        .text_color(farbschema::zahl_ungelesen(cx.theme())),
                )
            })
            .children(self.listenmenue(cx));

        let suchzeile = div()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Input::new(&self.suchfeld)
                    .small()
                    .prefix(Icon::new(Symbol::Search).xsmall())
                    .cleanable(true),
            );

        if let Some(ergebnis) = &self.suchergebnis {
            let anzahl = ergebnis.treffer.len();
            let liste = if anzahl == 0 {
                div()
                    .p_4()
                    .child(leise(
                        if ergebnis.nur_lokal {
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
                    anzahl,
                    cx.processor(|dies, bereich: Range<usize>, _window, cx| {
                        bereich
                            .map(|stelle| dies.trefferzeile(stelle, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.treffer_bildlauf)
                .flex_1()
                .into_any_element()
            };
            let kopf = h_flex()
                .h(px(KOPFHOEHE))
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
                .child(leise(
                    match anzahl as u32 {
                        0 => "keine Treffer".to_owned(),
                        1 => "1 Treffer".to_owned(),
                        SUCHTREFFER => format!("die neuesten {SUCHTREFFER}"),
                        n => format!("{n} Treffer"),
                    },
                    cx,
                ));
            return v_flex()
                .w(relative(0.26))
                .min_w(px(340.0))
                .max_w(px(540.0))
                .h_full()
                .flex_shrink_0()
                .border_r_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
                .child(kopf)
                .child(suchzeile)
                .child(liste)
                .child(self.serversuche_leiste(cx));
        }

        let leer = if self.gewaehlter_ordner.is_none() {
            Some("Kein Ordner gewählt.".to_owned())
        } else if self.laedt {
            Some("lädt…".to_owned())
        } else if self.listenlaenge() == 0 {
            Some(listenwahl::leer_hinweis(
                self.listenwahl.filter,
                &ordner.map(ordner_anzeigename).unwrap_or_default(),
            ))
        } else {
            None
        };

        let liste = match leer {
            Some(text) => div().p_4().child(leise(text, cx)).into_any_element(),
            None => uniform_list(
                "gespraeche",
                self.listenlaenge(),
                cx.processor(|dies, bereich: Range<usize>, window, cx| {
                    dies.ende_in_sicht(bereich.end, window, cx);
                    bereich
                        .map(|stelle| match dies.threads.get(stelle) {
                            Some(_) => dies.gespraechszeile(stelle, cx),
                            None => dies.endzeile(px(ZEILENHOEHE), cx),
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.liste_bildlauf)
            .flex_1()
            .into_any_element(),
        };

        // Die Liste wächst mit dem Fenster, in Grenzen: Auf einem breiten
        // Schirm passen längere Betreffs, auf einem schmalen bleibt dem
        // Lesen genug Platz.
        v_flex()
            .w(relative(0.26))
            .min_w(px(340.0))
            .max_w(px(540.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
            // Bei einer Auswahl tritt ihre Leiste an die Stelle des Kopfs —
            // gleich hoch, damit keine Zeile unter dem Zeiger wegrutscht.
            .child(match self.auswahl_kopf(cx) {
                Some(auswahl) => auswahl,
                None => kopf.into_any_element(),
            })
            .child(suchzeile)
            .children(self.filterleiste(cx))
            .children(self.kalender_zeile(cx))
            .child(liste)
            .children(self.rueckgaengig_leiste(cx))
    }

    /// Unter den Treffern: der Knopf für die Suche beim Server, solange nur
    /// hier gesucht ist; danach, was sie ergeben hat.
    fn serversuche_leiste(&self, cx: &mut Context<Self>) -> AnyElement {
        let leiste = h_flex()
            .flex_shrink_0()
            .px_4()
            .py_2()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border);
        let Some(ergebnis) = &self.suchergebnis else {
            return leiste.into_any_element();
        };
        if self.serversuche.as_deref() == Some(ergebnis.abfrage.as_str()) {
            return leiste
                .child(leise("Suche auf dem Server …", cx))
                .into_any_element();
        }
        if ergebnis.nur_lokal {
            return leiste
                .child(
                    Button::new("auf-dem-server-suchen")
                        .outline()
                        .xsmall()
                        .icon(Icon::new(Symbol::Search))
                        .label("Auch auf dem Server suchen")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.auf_dem_server_suchen(window, cx)
                        })),
                )
                .child(leise("oder Enter", cx))
                .into_any_element();
        }
        let text = if ergebnis.nicht_durchsucht.is_empty() {
            "Auch auf dem Server gesucht.".to_owned()
        } else {
            let namen: Vec<String> = ergebnis
                .nicht_durchsucht
                .iter()
                .map(|id| {
                    self.ordner
                        .iter()
                        .find(|ordner| &ordner.id == id)
                        .map(ordner_anzeigename)
                        .unwrap_or_else(|| {
                            id.split_once('/')
                                .map_or(id.as_str(), |(_, pfad)| pfad)
                                .to_owned()
                        })
                })
                .collect();
            format!(
                "Auch auf dem Server gesucht — nicht in {}.",
                namen.join(", ")
            )
        };
        leiste.child(leise(text, cx)).into_any_element()
    }

    /// Eine Zeile der Suchtreffer: Betreff mit hervorgehobenen Wörtern, der
    /// Ordner, in dem das Gespräch liegt, und ein Ausschnitt um den ersten
    /// Treffer im Text.
    fn trefferzeile(&self, stelle: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(treffer) = self
            .suchergebnis
            .as_ref()
            .and_then(|ergebnis| ergebnis.treffer.get(stelle))
        else {
            return div().id(("suchtreffer", stelle));
        };
        let thread = &treffer.zeile;
        let offen = self.gewaehltes_gespraech.as_deref() == Some(thread.thread_id.as_str())
            && self.gespraech_ordner.as_deref() == Some(treffer.ordner_id.as_str());
        let (ordner_id, thread_id) = (treffer.ordner_id.clone(), thread.thread_id.clone());
        let ordnername = self
            .ordner
            .iter()
            .find(|ordner| ordner.id == treffer.ordner_id)
            .map(ordner_anzeigename)
            .unwrap_or_else(|| treffer.ordner_pfad.clone());
        let theme = cx.theme();
        let hervorhebung = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: farbschema::trefferschrift(theme),
            background_color: Some(theme.warning.opacity(0.28)),
            ..Default::default()
        };

        let punkt = div()
            .w(px(8.0))
            .flex_shrink_0()
            .when(thread.ungelesen, |punkt| {
                punkt.h(px(8.0)).rounded_full().bg(theme.list_active_border)
            });

        let ausschnitt = if treffer.ausschnitt.is_empty() {
            div()
                .truncate()
                .child(thread.beteiligte.join(", "))
                .into_any_element()
        } else {
            div()
                .truncate()
                .child(hervorgehoben(&treffer.ausschnitt, hervorhebung))
                .into_any_element()
        };

        h_flex()
            .id(("suchtreffer", stelle))
            .w_full()
            .h(px(78.0))
            .pl_2()
            .pr_4()
            .gap_2()
            .items_center()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .when(offen, |zeile| zeile.bg(theme.list_active))
            .when(!offen, |zeile| {
                zeile.hover(|stil| stil.bg(theme.list_hover))
            })
            .cursor_pointer()
            .child(punkt)
            .child(absenderbild::absenderkreis(thread.absenderbild.as_ref(), theme))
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
                                    .when(thread.ungelesen, |text| {
                                        text.font_weight(FontWeight::BOLD)
                                    })
                                    .child(hervorgehoben(&treffer.betreff, hervorhebung)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(zeitpunkt(thread.letzte_nachricht_am)),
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
                                    .child(ordnername),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.beteiligte.join(", ")),
                            )
                            .when(thread.anzahl > 1, |zeile| {
                                zeile.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .rounded_md()
                                        .bg(theme.secondary)
                                        .child(thread.anzahl.to_string()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .min_w_0()
                            .child(ausschnitt),
                    ),
            )
            .on_click(cx.listener(move |dies, _, window, cx| {
                dies.gespraech_oeffnen(ordner_id.clone(), thread_id.clone(), window, cx)
            }))
    }

    fn gespraechszeile(&self, stelle: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let thread = &self.threads[stelle];
        let offen = self.gewaehltes_gespraech.as_deref() == Some(thread.thread_id.as_str())
            || self.zeile_ist_maske(&thread.thread_id);
        let ausgewaehlt = self.ist_ausgewaehlt(&thread.thread_id);
        let gezogen = self.gezogen_fuer(stelle);
        let theme = cx.theme();

        // Ungelesen zeigt ein Punkt in eigener Spalte, nicht nur Fettdruck:
        // Fettdruck allein ist für manche Leute kein Unterschied. Die Spalte
        // bleibt auch ohne Punkt frei, damit die Betreffs untereinander
        // anfangen.
        let punkt = div()
            .w(px(8.0))
            .flex_shrink_0()
            .when(thread.ungelesen, |punkt| {
                punkt.h(px(8.0)).rounded_full().bg(theme.list_active_border)
            });

        h_flex()
            .id(("gespraech", stelle))
            .w_full()
            .h(px(ZEILENHOEHE))
            .pl_2()
            .pr_4()
            .gap_2()
            .items_center()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .when(offen || ausgewaehlt, |zeile| zeile.bg(theme.list_active))
            .when(ausgewaehlt, |zeile| {
                zeile.border_l_2().border_color(theme.list_active_border)
            })
            .when(!offen && !ausgewaehlt, |zeile| {
                zeile.hover(|stil| stil.bg(theme.list_hover))
            })
            .cursor_pointer()
            .child(punkt)
            .child(absenderbild::absenderkreis(thread.absenderbild.as_ref(), theme))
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
                                    .when(thread.ungelesen, |text| {
                                        text.font_weight(FontWeight::BOLD)
                                    })
                                    .child(thread.betreff.clone()),
                            )
                            .child(match thread.schlummert_bis {
                                // Was schläft, zeigt, wann es wiederkommt.
                                Some(bis) => h_flex()
                                    .flex_shrink_0()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(theme.warning)
                                    .child(Icon::new(Symbol::AlarmClock).xsmall())
                                    .child(format!("bis {}", zeitpunkt(bis))),
                                None => h_flex()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(if thread.ungelesen {
                                        farbschema::akzentschrift(theme)
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(zeitpunkt(thread.letzte_nachricht_am)),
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
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.beteiligte.join(", ")),
                            )
                            .when(thread.anzahl > 1, |zeile| {
                                zeile.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .rounded_md()
                                        .bg(theme.secondary)
                                        .child(thread.anzahl.to_string()),
                                )
                            })
                            .when(thread.hat_anhang, |zeile| {
                                zeile.child(Icon::new(Symbol::Paperclip).xsmall())
                            })
                            .when(thread.markiert, |zeile| {
                                zeile.child(
                                    Icon::new(Symbol::StarFill)
                                        .xsmall()
                                        .text_color(theme.warning),
                                )
                            }),
                    ),
            )
            .when_some(gezogen, |zeile, gezogen| {
                zeile.on_drag(gezogen, |gezogen, griff, _, cx| {
                    cx.new(|_| ziehen::Ziehbild::von(gezogen, griff))
                })
            })
            .on_click(cx.listener(move |dies, ereignis: &ClickEvent, window, cx| {
                dies.zeile_geklickt(stelle, ereignis, window, cx)
            }))
    }

    /// Die geöffnete Post: oben die Werkzeugleiste, darunter der Betreff
    /// und die Nachrichten, älteste zuerst — ein Verlauf liest sich von oben
    /// nach unten.
    ///
    /// Die Spalte füllt, was neben der Liste frei ist, und wächst mit dem
    /// Fenster — so wie in Outlook oder Thunderbird. Eine feste Höchstbreite
    /// liess sie auf einem breiten Schirm schmal stehen, während daneben
    /// Platz lag (Bastian, 14.12.2026).
    fn spalte_gespraech(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ist_markiert = self.aktuelle_zeile().is_some_and(|zeile| zeile.markiert);
        let ist_ungelesen = self.aktuelle_zeile().is_some_and(|zeile| zeile.ungelesen);
        let betreff = self.gespraechsbetreff().unwrap_or_default().to_owned();

        // Antworten in der Leiste meint die letzte aufgeklappte Nachricht —
        // wer auf eine andere antworten will, nimmt die Knöpfe an ihr. Nicht
        // einfach die letzte: Die kann gerade erst gekommen sein, und dann
        // ginge die Antwort an jemanden, dessen Mail niemand gelesen hat.
        let letzte = antwortziel(&self.nachrichten, &self.aufgeklappt);
        let letzte_id = letzte.map(|nachricht| nachricht.id.clone());
        let mehrere =
            letzte.is_some_and(|nachricht| nachricht.an.len() + nachricht.kopie.len() > 1);
        let antwort = |name: &'static str,
                       symbol: Symbol,
                       hinweis: &'static str,
                       art: Schreibart,
                       cx: &mut Context<Self>| {
            let id = letzte.map(|nachricht| nachricht.id.clone());
            werkzeug(name, symbol, hinweis)
                .disabled(id.is_none())
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.schreiben_oeffnen(art, id.clone(), None, window, cx)
                }))
        };

        let leiste = h_flex()
            .h(px(KOPFHOEHE))
            .flex_shrink_0()
            .px_3()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(antwort(
                "antworten",
                Symbol::Reply,
                "Antworten",
                Schreibart::Antworten,
                cx,
            ))
            .when(mehrere, |leiste| {
                leiste.child(antwort(
                    "allen",
                    Symbol::ReplyAll,
                    "Allen antworten",
                    Schreibart::AllenAntworten,
                    cx,
                ))
            })
            .child(antwort(
                "weiterleiten",
                Symbol::Forward,
                "Weiterleiten",
                Schreibart::Weiterleiten,
                cx,
            ))
            .child(trennstrich(cx))
            .child(
                werkzeug("archivieren", Symbol::Archive, "Archivieren").on_click(cx.listener(
                    |dies, _, window, cx| dies.wegraeumen(Ordnerrolle::Archiv, window, cx),
                )),
            )
            .child(
                werkzeug("papierkorb", Symbol::Trash, "In den Papierkorb").on_click(cx.listener(
                    |dies, _, window, cx| dies.wegraeumen(Ordnerrolle::Papierkorb, window, cx),
                )),
            )
            .child(self.schlummer_knopf("schlummern", false, cx))
            .child(trennstrich(cx))
            .child(
                werkzeug(
                    "gelesen",
                    if ist_ungelesen {
                        Symbol::MailOpen
                    } else {
                        Symbol::Mail
                    },
                    if ist_ungelesen {
                        "Als gelesen markieren"
                    } else {
                        "Als ungelesen markieren"
                    },
                )
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.gelesen_setzen(ist_ungelesen, window, cx)
                })),
            )
            .child(
                Button::new("markieren")
                    .ghost()
                    .small()
                    .when(ist_markiert, |knopf| {
                        knopf.icon(Icon::new(Symbol::StarFill).text_color(cx.theme().warning))
                    })
                    .when(!ist_markiert, |knopf| knopf.icon(Symbol::Star))
                    .tooltip(if ist_markiert {
                        "Markierung entfernen"
                    } else {
                        "Markieren"
                    })
                    .on_click(cx.listener(move |dies, _, window, cx| {
                        dies.markieren(!ist_markiert, window, cx)
                    })),
            )
            .child(div().flex_1())
            .child(
                werkzeug("schliessen", Symbol::X, "Schließen")
                    .on_click(cx.listener(|dies, _, _window, cx| dies.zurueck(cx))),
            );

        // Kein Innenabstand an der Spalte: Die Originalansicht einer Mail
        // reicht bis an die Kanten (wie in Outlook und Thunderbird). Den
        // Abstand tragen Betreff, Köpfe und Texte selbst.
        let endet_im_original = self.originalansicht
            && self.nachrichten.last().is_some_and(|letzte| {
                self.aufgeklappt.contains(&letzte.id)
                    && matches!(letzte.koerper, mail_core::Koerper::Html { .. })
            });
        let mut inhalt = v_flex()
            .w_full()
            .min_h_full()
            .pt_6()
            .when(!endet_im_original, |inhalt| inhalt.pb_10())
            .child(
                div()
                    .px_8()
                    .pb_4()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_normal()
                    .child(betreff),
            );

        if self.nachrichten.is_empty() {
            inhalt = inhalt.child(div().px_8().child(leise(
                if self.gespraech_laedt {
                    "lädt…"
                } else {
                    // Nicht „lädt…": Ein leeres Ergebnis ist ein Befund, kein
                    // Zwischenstand. Wer hier ewig „lädt…" zeigt, lässt den
                    // Benutzer auf etwas warten, das nie kommt.
                    "Keine Nachrichten in diesem Gespräch."
                },
                cx,
            )));
        }

        let gebuendelt = if self.buendel_offen {
            None
        } else {
            buendel(&self.nachrichten, &self.aufgeklappt)
        };
        for (stelle, nachricht) in self.nachrichten.iter().enumerate() {
            if let Some(bereich) = &gebuendelt
                && bereich.contains(&stelle)
            {
                // Das Bündel steht an der Stelle seiner ersten Nachricht.
                if stelle == bereich.start {
                    inhalt = inhalt.child(self.buendelzeile(bereich.len(), cx));
                }
                continue;
            }
            let karte = if self.aufgeklappt.contains(&nachricht.id) {
                self.karte_offen(
                    stelle,
                    nachricht,
                    letzte_id.as_ref() == Some(&nachricht.id),
                    cx,
                )
                .into_any_element()
            } else {
                self.karte_zu(stelle, nachricht, cx).into_any_element()
            };
            inhalt = inhalt.child(karte);
        }

        if let Some(hinweis) = &self.hinweis {
            inhalt = inhalt.child(div().px_8().pt_3().child(leise(hinweis.clone(), cx)));
        }

        let dies = cx.entity().downgrade();
        v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(leiste)
            .child(
                div()
                    .id("spalte-gespraech")
                    .flex_1()
                    .overflow_y_scroll()
                    // Ein Druck ausserhalb jeder Originalansicht beginnt
                    // vielleicht eine Auswahl in der schlichten: Die
                    // Markierung im Original geht dann.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|dies, ereignis: &MouseDownEvent, window, cx| {
                            if !dies.in_einem_original(ereignis.position) {
                                dies.originalauswahl_aufheben(None, window, cx);
                            }
                        }),
                    )
                    .child(inhalt)
                    .context_menu(move |menue, window, cx| {
                        let im_original = dies
                            .upgrade()
                            .is_some_and(|dies| dies.read(cx).auswahl_original.is_some());
                        let markiert =
                            im_original || gpui_kit::base::TextSelection::has_selection(window, cx);
                        let dies = dies.clone();
                        menue.item(PopupMenuItem::new("Kopieren").disabled(!markiert).on_click(
                            move |_, window, cx| {
                                dies.update(cx, |dies, cx| dies.kopieren(window, cx)).ok();
                            },
                        ))
                    }),
            )
            // Unter der Rückfrage stünde die Statuszeile nur im Weg.
            .when_some(
                self.zeiger_ziel
                    .clone()
                    .filter(|_| self.verweis_frage.is_none()),
                |spalte, ziel| spalte.child(verweis::statuszeile(ziel, cx)),
            )
            .when_some(self.verweis_frage.as_ref(), |spalte, frage| {
                spalte.child(verweis::rueckfrage_zeichnen(frage, cx))
            })
    }

    /// „3 weitere Nachrichten“: ältere gelesene, zwischen der ersten und den
    /// letzten beiden. Ein Klick löst das Bündel für dieses Gespräch auf.
    fn buendelzeile(&self, anzahl: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        h_flex()
            .id("buendel")
            .gap_2()
            .py_1p5()
            .px_8()
            .justify_center()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .hover(|stil| stil.bg(theme.list_hover))
            .cursor_pointer()
            .child(Icon::new(Symbol::ChevronDown).xsmall())
            .child(format!("{anzahl} weitere Nachrichten"))
            .on_click(cx.listener(|dies, _, _window, cx| {
                dies.buendel_offen = true;
                cx.notify();
            }))
    }

    /// Eine zugeklappte Nachricht: Absender, Anfang des Textes, Zeit.
    fn karte_zu(
        &self,
        stelle: usize,
        nachricht: &NachrichtAnsicht,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = nachricht.id.clone();
        let vorschau: String = nachricht
            .koerper_text()
            .lines()
            .map(str::trim)
            .filter(|zeile| !zeile.is_empty() && !zeile.starts_with('>'))
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(160)
            .collect();
        let theme = cx.theme();
        // Ungelesen wie in der Liste: ein Punkt, nicht nur Fettdruck. Er
        // steht am Rand, damit die Absender untereinander bleiben.
        let punkt = h_flex()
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
        h_flex()
            .id(("zu", stelle))
            .relative()
            .when(nachricht.ungelesen, |karte| karte.child(punkt))
            .gap_3()
            .py_3()
            .px_8()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .hover(|stil| stil.bg(theme.list_hover))
            .cursor_pointer()
            .child(absenderbild(
                &name_oder_adresse(&nachricht.von),
                AVATAR,
                cx.theme().is_dark(),
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .font_weight(if nachricht.ungelesen {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .child(name_oder_adresse(&nachricht.von)),
            )
            .when(nachricht.von_mir, |karte| karte.child(du_marke(cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .when(nachricht.ungelesen, |text| {
                        text.font_weight(FontWeight::BOLD)
                    })
                    .when(!nachricht.ungelesen, |text| {
                        text.text_color(theme.muted_foreground)
                    })
                    .child(vorschau),
            )
            .children(
                self.bezug(stelle, nachricht)
                    .map(|name| bezugsmarke(name, cx)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(zeitpunkt(nachricht.gesendet_am)),
            )
            .on_click(
                cx.listener(move |dies, _, window, cx| dies.aufklappen(id.clone(), window, cx)),
            )
    }

    /// Eine ausgeklappte Nachricht. Ein Klick auf den Kopf klappt sie zu.
    fn karte_offen(
        &self,
        stelle: usize,
        nachricht: &NachrichtAnsicht,
        ist_letzte: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = nachricht.id.clone();
        let zitate_zeigen = self.zitate_offen.contains(&nachricht.id);
        let theme = cx.theme().colors;

        let mut empfaenger = Vec::new();
        if !nachricht.an.is_empty() {
            empfaenger.push(format!("an {}", adressfeld(&nachricht.an)));
        }
        if !nachricht.kopie.is_empty() {
            empfaenger.push(format!("Kopie {}", adressfeld(&nachricht.kopie)));
        }

        // Textmails bleiben Text, HTML-Mails werden gezeichnet. Welche
        // Form vorliegt, hat der Kern entschieden. Der Umschalter steht im
        // Kopf bei Datum und Knöpfen, nicht über der Mail.
        let ist_html = matches!(nachricht.koerper, mail_core::Koerper::Html { .. });
        let im_original = ist_html && self.originalansicht;
        let ansichtsknopf = Button::new(("ansicht", stelle))
            .ghost()
            .xsmall()
            .label(if self.originalansicht {
                "Schlichte Ansicht"
            } else {
                "Originalansicht"
            })
            .on_click(cx.listener(|dies, _, _window, cx| {
                dies.originalansicht = !dies.originalansicht;
                cx.notify();
            }));

        // Wird die Spalte zu schmal für Name, Datum und Knöpfe nebeneinander,
        // rutschen Datum und Knöpfe in eine eigene Zeile, statt den Namen auf
        // nichts zu drücken.
        let kopf = h_flex()
            .flex_wrap()
            .gap_3()
            .items_start()
            .child(absenderbild(
                &name_oder_adresse(&nachricht.von),
                AVATAR,
                cx.theme().is_dark(),
            ))
            .child(
                v_flex()
                    .id(("kopf", stelle))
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
                                    .child(name_oder_adresse(&nachricht.von)),
                            )
                            .when(nachricht.von.name.is_some(), |zeile| {
                                zeile.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("<{}>", nachricht.von.adresse)),
                                )
                            })
                            .when(nachricht.von_mir, |zeile| zeile.child(du_marke(cx)))
                            .children(
                                self.bezug(stelle, nachricht)
                                    .map(|name| bezugsmarke(name, cx)),
                            ),
                    )
                    .when(!empfaenger.is_empty(), |kopf| {
                        kopf.child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(empfaenger.join(" · ")),
                        )
                    })
                    .on_click(cx.listener(move |dies, _, window, cx| {
                        dies.aufklappen(id.clone(), window, cx)
                    })),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .ml_auto()
                    .gap_1()
                    .items_center()
                    .when(ist_html, |gruppe| gruppe.child(ansichtsknopf))
                    .child(
                        div()
                            .pr_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(zeitpunkt_lang(nachricht.gesendet_am)),
                    )
                    .child(self.nachrichtenknoepfe(stelle, nachricht, cx)),
            );

        // Aufbau wie die Leseansicht von Outlook und Thunderbird: oben der
        // Kopf (Absender, Empfänger, Datum, Knöpfe, Anhänge) mit Abstand zum
        // Rand, darunter die Mail. Ihre Originalansicht reicht bis an die
        // Kanten der Spalte — kein Blatt, keine Rundung —, ihr eigener
        // Hintergrund ist die Fläche. Text und schlichte Ansicht stehen
        // unter dem Namen, nicht unter dem Bild: So bildet die linke Kante
        // des Textes eine Linie über alle Nachrichten.
        let eingerueckt = || div().px_8().pl(px(32.0 + AVATAR + 12.0));
        let mut vorspann = v_flex().gap_3();
        let mut vorspann_leer = true;

        // Betreff nur, wenn er sich vom Gesprächsbetreff unterscheidet —
        // sonst steht zwölfmal dasselbe untereinander.
        if self.gespraechsbetreff() != Some(nachricht.betreff.as_str()) {
            vorspann_leer = false;
            vorspann = vorspann.child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(nachricht.betreff.clone()),
            );
        }

        // Anhänge gehören zum Kopf (Outlook): Unter einer langen Mail sähe
        // sie niemand.
        if !nachricht.anhaenge.is_empty() {
            let mut ablage = h_flex().gap_2().flex_wrap();
            for (nummer, anhang) in nachricht.anhaenge.iter().enumerate() {
                let zum_oeffnen = anhang.clone();
                let zum_speichern = anhang.clone();
                ablage = ablage.child(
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
                                .child(div().text_sm().truncate().child(anhang.dateiname.clone()))
                                .child(leise(groesse_lesbar(anhang.groesse), cx)),
                        )
                        .child(
                            werkzeug(
                                SharedString::from(format!("oeffnen-{stelle}-{nummer}")),
                                Symbol::ExternalLink,
                                "Öffnen",
                            )
                            .xsmall()
                            .on_click(cx.listener(
                                move |dies, _, window, cx| {
                                    dies.anhang_holen(zum_oeffnen.clone(), false, window, cx)
                                },
                            )),
                        )
                        .child(
                            werkzeug(
                                SharedString::from(format!("speichern-{stelle}-{nummer}")),
                                Symbol::Download,
                                "In Downloads speichern",
                            )
                            .xsmall()
                            .on_click(cx.listener(
                                move |dies, _, window, cx| {
                                    dies.anhang_holen(zum_speichern.clone(), true, window, cx)
                                },
                            )),
                        ),
                );
            }
            vorspann_leer = false;
            vorspann = vorspann.child(ablage);
        }

        let bilderleiste = self.bilderleiste(stelle, nachricht, cx);
        let falte = self.faltleiste(stelle, nachricht, cx);
        let mail = match &nachricht.koerper {
            mail_core::Koerper::Html { .. } if im_original => v_flex()
                .w_full()
                .border_t_1()
                .border_color(theme.border)
                .when(ist_letzte, |flaeche| {
                    flaeche
                        .flex_1()
                        .when_some(self.grund_der_mail(&nachricht.id), |flaeche, grund| {
                            flaeche.bg(grund)
                        })
                })
                .child(self.original_zeichnen(stelle, &nachricht.id, cx)),
            mail_core::Koerper::Text { inhalt } => {
                let inhalt = self.fassung(nachricht).unwrap_or(inhalt);
                eingerueckt().child(self.text_zeichnen(
                    stelle,
                    &nachricht.id,
                    inhalt,
                    zitate_zeigen,
                    cx,
                ))
            }
            mail_core::Koerper::Html { dokument, .. } => {
                let dokument = self.fassung_dokument(nachricht).unwrap_or(dokument);
                eingerueckt().child(self.dokument_zeichnen(
                    stelle,
                    &nachricht.id,
                    dokument,
                    zitate_zeigen,
                    cx,
                ))
            }
        };

        v_flex()
            .border_t_1()
            .border_color(theme.border)
            .child(div().px_8().pt_4().pb_3().child(kopf))
            .when(!vorspann_leer, |karte| {
                karte.child(eingerueckt().pb_3().child(vorspann))
            })
            .children(bilderleiste)
            // Über der Mail, wie die Bilderleiste: Dort steht sie auf dem
            // Grund der App und nicht auf dem fremden der Mail, und bei
            // aufgeklapptem Verlauf bleibt „ausblenden“ in Reichweite.
            .children(falte)
            // Endet das Gespräch mit dieser Mail im Original, reicht ihr
            // Grund bis an den unteren Rand der Spalte (Outlook, Thunderbird)
            // — sonst endete eine kurze Mail als Fläche mitten in der Spalte,
            // und die Ansicht läse wieder wie eine Karte. Antworten steht im
            // Kopf und in der Werkzeugleiste, nicht noch einmal darunter.
            .when(im_original && ist_letzte, |karte| karte.flex_1())
            .child(mail)
            .when(!im_original || !ist_letzte, |karte| karte.pb_4())
    }

    /// Auf wen eine Nachricht antwortet — nur, wenn es nicht die direkt
    /// darüber ist. Dort versteht es sich von selbst; ein Hinweis an jeder
    /// Zeile wäre Lärm. Nötig ist er, wo ein Seitenstrang beginnt.
    fn bezug(&self, stelle: usize, nachricht: &NachrichtAnsicht) -> Option<String> {
        let bezug = nachricht.antwort_auf.as_deref()?;
        if stelle > 0
            && self
                .nachrichten
                .get(stelle - 1)
                .is_some_and(|davor| davor.id == bezug)
        {
            return None;
        }
        let ziel = self.nachrichten.iter().find(|andere| andere.id == bezug)?;
        Some(if ziel.von_mir {
            "auf deine Nachricht".to_owned()
        } else {
            format!("auf {}", name_oder_adresse(&ziel.von))
        })
    }

    /// Über einer offenen Nachricht, gebaut wie die Bilderleiste: was
    /// ausgeblendet ist und je ein Knopf, es zu zeigen. Nur, was der Kern
    /// als belegt gefaltet hat (`faden.rs`).
    fn faltleiste(
        &self,
        stelle: usize,
        nachricht: &NachrichtAnsicht,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let faltung = nachricht.faltung.as_ref()?;
        let verlauf_offen = self.verlauf_offen.contains(&nachricht.id);
        let signatur_offen = self.signatur_offen.contains(&nachricht.id);
        let verlauf = faltung.ohne_verlauf.is_some().then(|| {
            let id = nachricht.id.clone();
            let text = match (verlauf_offen, faltung.zitierte) {
                (true, _) => "Verlauf eingeblendet".to_owned(),
                (false, 1) => {
                    "1 zitierte Nachricht ausgeblendet — sie steht oben im Gespräch".to_owned()
                }
                (false, anzahl) => format!(
                    "{anzahl} zitierte Nachrichten ausgeblendet — alle stehen oben im Gespräch"
                ),
            };
            (
                text,
                Button::new(("verlauf", stelle))
                    .outline()
                    .xsmall()
                    .label(if verlauf_offen {
                        "Verlauf ausblenden"
                    } else {
                        "Verlauf zeigen"
                    })
                    .on_click(cx.listener(move |dies, _, _window, cx| {
                        dies.verlauf_umschalten(id.clone(), cx)
                    })),
            )
        });
        // Bei offenem Verlauf steht die Mail ganz da, samt Signatur.
        let signatur = faltung
            .signatur_zeile
            .as_ref()
            .filter(|_| faltung.ohne_signatur.is_some() && !verlauf_offen)
            .map(|zeile| {
                let id = nachricht.id.clone();
                (
                    format!("Signatur wie zuvor: {zeile}"),
                    Button::new(("signatur", stelle))
                        .outline()
                        .xsmall()
                        .label(if signatur_offen {
                            "Signatur kürzen"
                        } else {
                            "Ganze Signatur"
                        })
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            dies.signatur_umschalten(id.clone(), cx)
                        })),
                )
            });
        if verlauf.is_none() && signatur.is_none() {
            return None;
        }
        let theme = cx.theme();
        let mut leiste = v_flex()
            .w_full()
            .gap_1()
            .px_8()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary);
        for (text, knopf) in signatur.into_iter().chain(verlauf) {
            leiste = leiste.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().flex_1().min_w_0().truncate().child(leise(text, cx)))
                    .child(knopf),
            );
        }
        Some(leiste)
    }

    /// Ein Klappknopf für zitierte Zeilen.
    fn zitatknopf(
        &self,
        nachricht: usize,
        gruppe: usize,
        nachricht_id: &str,
        zeilen: usize,
        offen: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = nachricht_id.to_owned();
        let knopf = Button::new(SharedString::from(format!("zitat-{nachricht}-{gruppe}")))
            .ghost()
            .xsmall()
            .icon(if offen {
                Symbol::ChevronUp
            } else {
                Symbol::ChevronDown
            })
            .label(if offen {
                "Zitat ausblenden".to_owned()
            } else if zeilen == 1 {
                "Zitat einblenden (1 Zeile)".to_owned()
            } else {
                format!("Zitat einblenden ({zeilen} Zeilen)")
            })
            .on_click(
                cx.listener(move |dies, _, _window, cx| dies.zitate_umschalten(id.clone(), cx)),
            )
            .into_any_element();
        // In einer Zeile für sich, links — sonst streckt die Spalte den
        // Knopf und die Beschriftung steht mitten im Text.
        h_flex().child(knopf).into_any_element()
    }

    /// Eine Textmail. Zitierte Zeilen („> …") sind eingeklappt, Adressen im
    /// Text anklickbar.
    fn text_zeichnen(
        &self,
        nachricht: usize,
        nachricht_id: &str,
        text: &str,
        zitate_zeigen: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut spalte = v_flex().gap_1().text_sm();
        for (gruppe, (zitat, zeilen)) in zeilengruppen(text).into_iter().enumerate() {
            let id = ElementId::from(SharedString::from(format!("text-{nachricht}-{gruppe}")));
            let inhalt = zeilen.join("\n");
            if !zitat {
                spalte = spalte.child(div().whitespace_normal().child(self.fliesstext(
                    id,
                    &verweise_finden(&inhalt),
                    cx,
                )));
                continue;
            }
            spalte = spalte.child(self.zitatknopf(
                nachricht,
                gruppe,
                nachricht_id,
                zeilen.len(),
                zitate_zeigen,
                cx,
            ));
            if zitate_zeigen {
                spalte = spalte.child(
                    div()
                        .pl_2()
                        .border_l_2()
                        .border_color(cx.theme().border)
                        .text_color(cx.theme().muted_foreground)
                        .whitespace_normal()
                        .child(self.fliesstext(id, &verweise_finden(&inhalt), cx)),
                );
            }
        }
        spalte
    }

    /// Antworten, Allen antworten, Weiterleiten als Symbole im Kopf JEDER
    /// Nachricht, nicht nur der letzten. Wer auf die dritte von fünf
    /// antwortet, meint die dritte.
    fn nachrichtenknoepfe(
        &self,
        stelle: usize,
        nachricht: &NachrichtAnsicht,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let knopf = |name: &'static str,
                     symbol: Symbol,
                     hinweis: &'static str,
                     art: Schreibart,
                     cx: &mut Context<Self>| {
            let id = nachricht.id.clone();
            werkzeug((name, stelle), symbol, hinweis)
                .xsmall()
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.schreiben_oeffnen(art, Some(id.clone()), None, window, cx)
                }))
        };
        // „Allen antworten" nur, wenn es mehr als einen gibt, dem man
        // antworten kann. Sonst ist es derselbe Knopf zweimal.
        let mehrere = nachricht.an.len() + nachricht.kopie.len() > 1;
        h_flex()
            .child(knopf(
                "antworten-an",
                Symbol::Reply,
                "Antworten",
                Schreibart::Antworten,
                cx,
            ))
            .when(mehrere, |leiste| {
                leiste.child(knopf(
                    "allen-an",
                    Symbol::ReplyAll,
                    "Allen antworten",
                    Schreibart::AllenAntworten,
                    cx,
                ))
            })
            .child(knopf(
                "weiterleiten-an",
                Symbol::Forward,
                "Weiterleiten",
                Schreibart::Weiterleiten,
                cx,
            ))
    }

    /// Die Schreibmaske. Steht dort, wo sonst das Gespräch steht: Man
    /// schreibt eine Mail nach der anderen, nicht drei nebeneinander.
    fn spalte_schreiben(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(maske) = &self.schreiben else {
            return div().into_any_element();
        };
        let titel = match maske.art {
            Schreibart::Neu => "Neue E-Mail",
            Schreibart::Antworten => "Antworten",
            Schreibart::AllenAntworten => "Allen antworten",
            Schreibart::Weiterleiten => "Weiterleiten",
        };
        let absender = self
            .konten
            .iter()
            .find(|konto| konto.id == maske.konto_id)
            .map(|konto| match &konto.absendername {
                Some(name) => format!("von {name} <{}>", konto.adresse),
                None => format!("von {}", konto.adresse),
            })
            .unwrap_or_default();

        let zeile = |beschriftung: &'static str, feld: &Entity<InputState>, cx: &App| {
            h_flex()
                .gap_2()
                .items_center()
                .child(div().w(px(72.0)).child(leise(beschriftung, cx)))
                .child(div().flex_1().child(Input::new(feld).small()))
        };

        let leiste = h_flex()
            .h(px(KOPFHOEHE))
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
                    .child(titel),
            )
            .children(maske.entwurf.anzeige().map(|anzeige| {
                // Gescheitert muss auffallen; der Grund steht unten in der Maske.
                let text = leise(anzeige.text(), cx);
                match anzeige {
                    entwuerfe::Anzeige::Gespeichert => text,
                    entwuerfe::Anzeige::NichtGesichert => text.text_color(cx.theme().danger),
                }
            }))
            .child(
                werkzeug("anhaengen", Symbol::Paperclip, "Dateien anhängen")
                    .on_click(cx.listener(|dies, _, window, cx| dies.dateien_waehlen(window, cx))),
            )
            .child(
                werkzeug("verwerfen", Symbol::Trash, "Verwerfen").on_click(
                    cx.listener(|dies, _, window, cx| dies.schreiben_verwerfen(window, cx)),
                ),
            )
            .child(
                werkzeug(
                    "maske-schliessen",
                    Symbol::X,
                    "Schließen — bleibt in „Entwürfe“",
                )
                .on_click(cx.listener(|dies, _, window, cx| {
                    dies.schreiben_schliessen(window, cx);
                })),
            )
            .child(
                Button::new("senden")
                    .primary()
                    .small()
                    .icon(Symbol::Send)
                    .loading(maske.laeuft)
                    .label(if maske.laeuft { "sendet…" } else { "Senden" })
                    .on_click(cx.listener(|dies, _, window, cx| dies.schreiben_senden(window, cx))),
            );

        let mut inhalt = v_flex()
            .gap_2()
            .w_full()
            .px_8()
            .py_6()
            .children(self.versand_hinweis(cx))
            .child(leise(absender, cx))
            .child(zeile("An", &maske.an, cx));

        if maske.kopie_zeigen {
            inhalt = inhalt.child(zeile("Kopie", &maske.kopie, cx)).child(zeile(
                "Blindkopie",
                &maske.blindkopie,
                cx,
            ));
        } else {
            inhalt = inhalt.child(
                h_flex().child(
                    Button::new("kopie-zeigen")
                        .ghost()
                        .xsmall()
                        .label("+ Kopie / Blindkopie")
                        .on_click(cx.listener(|dies, _, _window, cx| {
                            if let Some(maske) = dies.schreiben.as_mut() {
                                maske.kopie_zeigen = true;
                            }
                            cx.notify();
                        })),
                ),
            );
        }

        inhalt = inhalt
            .child(zeile("Betreff", &maske.betreff, cx))
            .child(self.schreibfeld_in_maske(maske, cx))
            .children(self.signatur_in_maske(cx));

        if !maske.anhaenge.is_empty() {
            let chip = |name: String, groesse: u64, cx: &App| {
                h_flex()
                    .gap_2()
                    .px_3()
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
                    .child(leise(groesse_lesbar(groesse), cx))
            };
            let mut ablage = h_flex().gap_2().flex_wrap();
            for (stelle, anhang) in maske.anhaenge.iter().enumerate() {
                ablage = ablage.child(
                    chip(anhang.dateiname.clone(), anhang.groesse, cx).child(
                        Button::new(("datei-weg", stelle))
                            .ghost()
                            .xsmall()
                            .icon(Symbol::X)
                            .tooltip("Entfernen")
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                dies.anhang_entfernen(stelle, window, cx)
                            })),
                    ),
                );
            }
            inhalt = inhalt.child(leise("Geht mit:", cx)).child(ablage);
        }

        if let Some(hinweis) = &self.hinweis {
            inhalt = inhalt.child(leise(hinweis.clone(), cx));
        }

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(leiste)
            .child(
                div()
                    .id("spalte-schreiben")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(inhalt),
            )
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
    fn grund_der_mail(&self, nachricht_id: &str) -> Option<Rgba> {
        self.originale
            .get(nachricht_id)?
            .gezeichnet
            .as_ref()?
            .grund
            .map(gpui_kit::rgb)
    }

    fn original_zeichnen(
        &self,
        stelle: usize,
        nachricht_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let original = self.originale.get(nachricht_id);
        let angefordert = original.map(|original| original.angefordert);
        let flaeche = original
            .map(|original| original.flaeche.clone())
            .unwrap_or_default();
        let gezeichnet = original.and_then(|original| original.gezeichnet.as_ref());
        let bilder = self
            .bilder
            .keys()
            .filter(|(id, _)| id == nachricht_id)
            .count();

        let dies = cx.entity().downgrade();
        let maus = dies.clone();
        let maus_id = nachricht_id.to_owned();
        let id = nachricht_id.to_owned();
        let messung = canvas(
            move |grenzen, window, app| {
                flaeche.set(grenzen);
                let breite = f32::from(grenzen.size.width).floor();
                let skala = window.scale_factor();
                // Nach einem Wechsel Hell/Dunkel neu zeichnen: Eine Mail mit
                // eigener dunkler Fassung sieht dann anders aus.
                let dunkel = app.theme().is_dark();
                if breite >= 1.0 && angefordert != Some((breite, skala, bilder, dunkel)) {
                    window.defer(app, move |window, app| {
                        dies.update(app, |dies, cx| {
                            dies.original_anfordern(id, breite, skala, window, cx)
                        })
                        .ok();
                    });
                }
            },
            {
                // Bewegung und Loslassen im ganzen Fenster: Wer markiert,
                // zieht oft über den Rand der Mail hinaus.
                let dies = maus.clone();
                let id = maus_id.clone();
                move |_, _, window, _app| {
                    window.on_mouse_event({
                        let dies = dies.clone();
                        let id = id.clone();
                        move |ereignis: &MouseMoveEvent, phase, window, app| {
                            if phase.bubble() {
                                dies.update(app, |dies, cx| {
                                    dies.original_maus_bewegt(id.clone(), ereignis, window, cx)
                                })
                                .ok();
                            }
                        }
                    });
                    window.on_mouse_event(move |ereignis: &MouseUpEvent, phase, window, app| {
                        if phase.bubble() && ereignis.button == MouseButton::Left {
                            dies.update(app, |dies, cx| {
                                dies.original_maus_hoch(id.clone(), ereignis, window, cx)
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

        let id = nachricht_id.to_owned();
        let zeiger = original.map(|original| &original.zeiger);
        let mut flaeche = div()
            .id(("original", stelle))
            .relative()
            .w_full()
            .overflow_hidden()
            .child(messung)
            // Hand über Verweisen, Schreibmarke über Text (#734).
            .when(zeiger.is_some_and(|ort| ort.verweis.is_some()), |f| {
                f.cursor_pointer()
            })
            .when(
                zeiger.is_some_and(|ort| ort.verweis.is_none() && ort.text),
                |f| f.cursor_text(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |dies, ereignis: &MouseDownEvent, window, cx| {
                    dies.original_maus_runter(id.clone(), ereignis, window, cx)
                }),
            );
        // Die Mail füllt die Spalte bis an die Kanten, auf ihrem eigenen
        // Hintergrund (#11523, früher ein abgerundetes Blatt mit Rand: „lenkt
        // ab“). Im Dunkeln steht eine helle Mail damit als helle Fläche unter
        // dem dunklen Kopf — wie in Outlook und Thunderbird.
        flaeche = match gezeichnet {
            Some(gezeichnet) => {
                let kacheln = gezeichnet
                    .kacheln
                    .iter()
                    .map(|(oben, breite, hoehe, bild)| {
                        img(ImageSource::Render(bild.clone()))
                            .absolute()
                            .top(px(*oben))
                            .left_0()
                            .w(px(*breite))
                            .h(px(*hoehe))
                    });
                match original.filter(|original| original.zu_breit()) {
                    // Breiter als die Spalte (feste 600 Punkte, schmales
                    // Fenster): waagerecht rollen wie Thunderbird, statt
                    // abzuschneiden. Das Mausrad bleibt bei der Spalte; die
                    // Mail rollt mit der Leiste, waagerechtem Wischen oder
                    // Umschalt+Rad.
                    Some(original) => flaeche
                        .h(px(gezeichnet.hoehe + ROLLLEISTE))
                        .child(
                            div()
                                .id(("original-rolle", stelle))
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .overflow_x_scroll()
                                .restrict_scroll_to_axis()
                                .track_scroll(&original.rolle)
                                .child(
                                    div()
                                        .relative()
                                        .flex_none()
                                        .w(px(gezeichnet.breite))
                                        .h(px(gezeichnet.hoehe))
                                        .children(kacheln),
                                ),
                        )
                        .horizontal_scrollbar(&original.rolle),
                    None => flaeche.h(px(gezeichnet.hoehe)).children(kacheln),
                }
            }
            None => flaeche
                .h(px(120.0))
                .px_8()
                .py_3()
                .child(leise("Wird gezeichnet …".to_owned(), cx)),
        };
        flaeche.into_any_element()
    }

    fn dokument_zeichnen(
        &self,
        nachricht: usize,
        nachricht_id: &str,
        dokument: &Dokument,
        zitate_zeigen: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut spalte = v_flex().gap_1p5().text_sm();
        // Wie viele Blöcke in Folge zitiert sind — für die Beschriftung des
        // Klappknopfs, der an Stelle des ersten steht.
        let mut zitat_seit: Option<usize> = None;

        for (stelle, block) in dokument.bloecke.iter().enumerate() {
            let zitiert = matches!(block, Block::Absatz { zitatebene, .. } if *zitatebene > 0);
            if zitiert && zitat_seit.is_none() {
                zitat_seit = Some(stelle);
                let laenge = dokument.bloecke[stelle..]
                    .iter()
                    .take_while(|block| matches!(block, Block::Absatz { zitatebene, .. } if *zitatebene > 0))
                    .count();
                spalte = spalte.child(self.zitatknopf(
                    nachricht,
                    stelle,
                    nachricht_id,
                    laenge,
                    zitate_zeigen,
                    cx,
                ));
            } else if !zitiert {
                zitat_seit = None;
            }
            if zitiert && !zitate_zeigen {
                continue;
            }

            let id = ElementId::from(SharedString::from(format!("block-{nachricht}-{stelle}")));
            let element: AnyElement = match block {
                Block::Absatz {
                    abschnitte,
                    zitatebene,
                } => {
                    let absatz = self.fliesstext(id, abschnitte, cx);
                    if *zitatebene > 0 {
                        // Zitate werden eingerückt UND mit einem Strich
                        // versehen: Einrückung allein geht beim Überfliegen
                        // unter, und bei vierfach gestapelten Verläufen
                        // bleibt sonst kein Platz mehr.
                        div()
                            .ml(px(10.0 * (*zitatebene as f32)))
                            .pl_2()
                            .border_l_2()
                            .border_color(cx.theme().border)
                            .text_color(cx.theme().muted_foreground)
                            .child(absatz)
                            .into_any_element()
                    } else {
                        absatz.into_any_element()
                    }
                }
                Block::Ueberschrift { stufe, abschnitte } => {
                    let groesse = match stufe {
                        1 => px(20.0),
                        2 => px(17.0),
                        3 => px(15.0),
                        _ => px(14.0),
                    };
                    div()
                        .text_size(groesse)
                        .font_weight(FontWeight::BOLD)
                        .child(self.fliesstext(id, abschnitte, cx))
                        .into_any_element()
                }
                Block::Listenpunkt {
                    abschnitte,
                    ebene,
                    nummer,
                } => {
                    let zeichen = match nummer {
                        Some(nummer) => format!("{nummer}."),
                        None => "•".to_owned(),
                    };
                    listenzeile(zeichen, *ebene as f32, self.fliesstext(id, abschnitte, cx))
                        .into_any_element()
                }
                Block::Trennlinie => div()
                    .my_1()
                    .h(px(1.0))
                    .w_full()
                    .bg(cx.theme().border)
                    .into_any_element(),
                Block::Bild { quelle, alt } => {
                    // `cid:`-Bilder kommen aus der Mail selbst und sind
                    // gleich da. Externe nur, wenn sie für diese Nachricht
                    // erlaubt wurden — sonst bleibt der Platzhalter.
                    match self.bilder.get(&(nachricht_id.to_owned(), quelle.clone())) {
                        Some(bild) => img(ImageSource::Image(bild.clone()))
                            .max_w(px(640.0))
                            .object_fit(ObjectFit::ScaleDown)
                            .into_any_element(),
                        None => {
                            let beschriftung = if alt.trim().is_empty() {
                                format!("[Bild: {}]", kurz(quelle))
                            } else {
                                format!("[Bild: {alt}]")
                            };
                            leise(beschriftung, cx).into_any_element()
                        }
                    }
                }
                Block::Tabellenzeile { zellen, kopfzeile } => {
                    tabellenzeile(zellen, *kopfzeile).into_any_element()
                }
            };

            spalte = spalte.child(element);
        }

        spalte
    }

    /// Ein Absatz mit fett, kursiv und Verweisen. GPUI zeichnet ihn als
    /// EINEN Text mit Hervorhebungen über Bereiche — das hält Zeilenumbruch
    /// und Auswahl über die Abschnittsgrenzen hinweg richtig.
    fn fliesstext(
        &self,
        id: ElementId,
        abschnitte: &[Abschnitt],
        cx: &mut Context<Self>,
    ) -> lesetext::Lesetext {
        let (text, hervorhebungen, verweise) = zusammensetzen(abschnitte, cx.theme().link);
        let (bereiche, ziele): (Vec<_>, Vec<_>) = verweise
            .into_iter()
            .map(|(bereich, ziel)| {
                let sichtbar = text.get(bereich.clone()).unwrap_or_default().to_owned();
                (bereich, (ziel, sichtbar))
            })
            .unzip();
        let ziele = std::rc::Rc::new(ziele);
        let reihenfolge = lesetext::reihenfolge_aus(&id);
        let dies = cx.entity().downgrade();
        let ueber = dies.clone();
        let ueber_ziele = ziele.clone();
        lesetext::Lesetext::new(id, text, hervorhebungen, cx.theme().selection)
            .reihenfolge(reihenfolge)
            .verweise(
                bereiche,
                move |nummer, window, cx| {
                    if let Some((ziel, sichtbar)) = ziele.get(nummer).cloned() {
                        dies.update(cx, |dies, cx| {
                            dies.verweis_geklickt(ziel, Some(sichtbar), window, cx)
                        })
                        .ok();
                    }
                },
                move |nummer, _window, cx| {
                    let ziel =
                        nummer.and_then(|nummer| ueber_ziele.get(nummer).map(|z| z.0.clone()));
                    ueber
                        .update(cx, |dies, cx| {
                            if dies.zeiger_ziel != ziel {
                                dies.zeiger_ziel = ziel;
                                cx.notify();
                            }
                        })
                        .ok();
                },
            )
    }

    /// Rechts, wenn nichts geöffnet ist.
    fn spalte_leer(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            .when_some(self.hinweis.clone(), |spalte, hinweis| {
                spalte.child(div().max_w(px(480.0)).text_sm().child(hinweis))
            })
    }

    /// Die Einstellungen: links die Konten, rechts das gewählte.
    fn spalte_einstellungen(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(einstellungen) = &self.einstellungen else {
            return div().into_any_element();
        };
        let browser_block = self.browser_block(einstellungen, cx);
        let bilderfreigaben = self.bilderfreigaben_zeigen(cx);
        let signatur_block = self.signatur_einstellungen(
            einstellungen.konto_id.as_deref(),
            &self.felder.signatur,
            cx,
        );
        let theme = cx.theme();

        // Die Kontenliste der Einstellungen
        let mut liste = v_flex()
            .gap_1()
            .p_4()
            .w(px(240.0))
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.border)
            .child(ueberschrift("Konten", cx));
        for (nummer, konto) in self.konten.iter().enumerate() {
            let id = konto.id.clone();
            let zustand = match &konto.gesundheit {
                Gesundheit::Gut => "● verbunden",
                Gesundheit::Wacklig { .. } => "● wacklig",
                Gesundheit::Kaputt { .. } => "● gestört",
                Gesundheit::AnmeldungNoetig { .. } => "● Anmeldung nötig",
                Gesundheit::Unbekannt => "○ nicht geprüft",
            };
            liste = liste.child(
                v_flex()
                    .child(
                        Button::new(("einst-konto", nummer))
                            .ghost()
                            .small()
                            .selected(einstellungen.konto_id.as_deref() == Some(konto.id.as_str()))
                            .label(konto.beschriftung.clone())
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                dies.einstellungen_oeffnen(Some(id.clone()), window, cx)
                            })),
                    )
                    .child(leise(format!("{} · {zustand}", konto.adresse), cx)),
            );
        }
        liste = liste.child(
            h_flex().pt_2().child(
                Button::new("konto-neu")
                    .ghost()
                    .small()
                    .selected(einstellungen.konto_id.is_none())
                    .label("+ Konto hinzufügen")
                    .on_click(cx.listener(|dies, _, window, cx| {
                        dies.einstellungen_oeffnen(None, window, cx)
                    })),
            ),
        );

        // Darstellung: gilt für das ganze Programm und dieses Gerät, nicht
        // für ein Konto — deshalb hier und nicht im Formular rechts.
        let mut darstellung = v_flex()
            .gap_1()
            .mt_4()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(ueberschrift("Darstellung", cx));
        for (nummer, (modus, beschriftung)) in Farbmodus::ALLE.into_iter().enumerate() {
            darstellung = darstellung.child(
                h_flex().child(
                    Button::new(("darstellung", nummer))
                        .ghost()
                        .small()
                        .selected(self.farbmodus == modus)
                        .label(beschriftung)
                        .on_click(cx.listener(move |dies, _, window, cx| {
                            dies.farbmodus_waehlen(modus, window, cx)
                        })),
                ),
            );
        }
        if self.farbmodus == Farbmodus::System {
            darstellung = darstellung.child(leise(
                if cx.theme().is_dark() {
                    "Das System zeigt gerade: dunkel"
                } else {
                    "Das System zeigt gerade: hell"
                },
                cx,
            ));
        }
        darstellung = darstellung.child(div().pt_2().child(ueberschrift("Farbschema", cx)));
        for (nummer, (schema, beschriftung)) in Farbschema::ALLE.into_iter().enumerate() {
            darstellung = darstellung.child(
                h_flex().child(
                    Button::new(("farbschema", nummer))
                        .ghost()
                        .small()
                        .selected(self.farbschema == schema)
                        .label(beschriftung)
                        .on_click(cx.listener(move |dies, _, window, cx| {
                            dies.farbschema_waehlen(schema, window, cx)
                        })),
                ),
            );
        }
        liste = liste.child(darstellung);

        // Schrift für Mails ohne Schriftangabe (#11585): wie Thunderbird
        // unter „Schriften“ — Gattung, auf Wunsch eine bestimmte Schrift.
        let mut schrift = v_flex()
            .gap_1()
            .mt_4()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(ueberschrift("Schrift in Mails", cx));
        for (nummer, (gattung, beschriftung)) in [
            (mail_html::Gattung::Serifenlos, "Serifenlos"),
            (mail_html::Gattung::MitSerifen, "Mit Serifen"),
        ]
        .into_iter()
        .enumerate()
        {
            schrift = schrift.child(
                h_flex().child(
                    Button::new(("mailschrift", nummer))
                        .ghost()
                        .small()
                        .selected(self.mailschrift.gattung == gattung)
                        .label(beschriftung)
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            let vorgabe = mail_html::Vorgabeschrift {
                                gattung,
                                schrift: dies.mailschrift.schrift.clone(),
                            };
                            dies.mailschrift_waehlen(vorgabe, cx)
                        })),
                ),
            );
        }
        if let Some((auswahl, _)) = &self.schriftauswahl {
            schrift = schrift.child(
                div().pt_1().max_w(px(260.0)).child(
                    Select::new(auswahl)
                        .small()
                        .placeholder(mailschrift::SYSTEMSTANDARD)
                        .menu_width(px(320.0))
                        .search_placeholder("Schrift suchen"),
                ),
            );
        }
        schrift = schrift.child(leise(
            "Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos.",
            cx,
        ));
        liste = liste.child(schrift);

        // Benachrichtigungen: wie die Darstellung Sache des Geräts.
        let mut benachrichtigungen = v_flex()
            .gap_1()
            .mt_4()
            .pt_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(ueberschrift("Benachrichtigungen", cx));
        for (nummer, (an, beschriftung)) in [(true, "Bei neuer Post"), (false, "Aus")]
            .into_iter()
            .enumerate()
        {
            benachrichtigungen = benachrichtigungen.child(
                h_flex().child(
                    Button::new(("benachrichtigungen", nummer))
                        .ghost()
                        .small()
                        .selected(self.benachrichtigungen.an == an)
                        .label(beschriftung)
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            dies.benachrichtigungen_waehlen(an, cx)
                        })),
                ),
            );
        }
        benachrichtigungen = benachrichtigungen.child(leise(
            "Wenn das Fenster nicht vorn ist: Absender und Betreff neuer Mails im Eingang.",
            cx,
        ));
        liste = liste
            .child(benachrichtigungen)
            .child(bilderfreigaben);

        // Das Formular
        let feld = |beschriftung: String, zustand: &Entity<InputState>, cx: &App| {
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(beschriftung),
                )
                .child(Input::new(zustand).small())
        };
        let felder = &self.felder;
        let jmap = einstellungen.protokoll == Protokoll::Jmap;
        let neu = einstellungen.konto_id.is_none();
        let gesperrt = einstellungen.laedt || einstellungen.laeuft;

        let protokollknopf = |id: &'static str, text: &'static str, protokoll: Protokoll| {
            let gewaehlt = einstellungen.protokoll == protokoll;
            Button::new(id)
                .small()
                .when(gewaehlt, |knopf| knopf.primary())
                .when(!gewaehlt, |knopf| knopf.outline())
                .label(text)
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.protokoll_waehlen(protokoll, window, cx)
                }))
        };

        let verschluesselungsknopf =
            |id: &'static str, text: &'static str, verschluesselung: Verschluesselung| {
                let gewaehlt = einstellungen.verschluesselung == verschluesselung;
                Button::new(id)
                    .small()
                    .when(gewaehlt, |knopf| knopf.primary())
                    .when(!gewaehlt, |knopf| knopf.outline())
                    .label(text)
                    .on_click(cx.listener(move |dies, _, window, cx| {
                        dies.verschluesselung_waehlen(verschluesselung, window, cx)
                    }))
            };

        let mut formular = v_flex()
            .gap_2()
            .p_4()
            .max_w(px(520.0))
            .child(ueberschrift(
                if neu {
                    "Konto hinzufügen"
                } else {
                    "Konto bearbeiten"
                },
                cx,
            ))
            .children(browser_block)
            .child(feld(
                "Bezeichnung (nur für dich)".into(),
                &felder.beschriftung,
                cx,
            ))
            .child(feld(
                "Absendername (steht im „Von“)".into(),
                &felder.absendername,
                cx,
            ))
            .child(feld("E-Mail-Adresse".into(), &felder.adresse, cx))
            .child(signatur_block);

        // Bei einem im Browser angemeldeten Konto gehören Server und Zugang
        // dem Anbieter; hier gäbe es nur etwas kaputtzumachen.
        if einstellungen.anbieter.is_none() {
            formular = formular
                .child(
                    v_flex().gap_0p5().child(leise("Protokoll", cx)).child(
                        h_flex()
                            .gap_1()
                            .child(protokollknopf("prot-imap", "IMAP + SMTP", Protokoll::Imap))
                            .child(protokollknopf("prot-jmap", "JMAP", Protokoll::Jmap)),
                    ),
                )
                .child(feld(
                    if jmap {
                        "JMAP-Server".into()
                    } else {
                        "IMAP-Server".into()
                    },
                    &felder.host,
                    cx,
                ))
                .child(feld(
                    format!(
                        "Port (leer = {})",
                        Formular::vorgabeport(einstellungen.protokoll)
                    ),
                    &felder.port,
                    cx,
                ))
                .when(!jmap, |formular| {
                    formular.child(
                        v_flex()
                            .gap_0p5()
                            .child(leise("Verschlüsselung beim Lesen", cx))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(verschluesselungsknopf(
                                        "vs-tls",
                                        "TLS",
                                        Verschluesselung::Tls,
                                    ))
                                    .child(verschluesselungsknopf(
                                        "vs-starttls",
                                        "STARTTLS",
                                        Verschluesselung::Starttls,
                                    )),
                            ),
                    )
                })
                .child(feld(
                    "Benutzername (leer = Adresse)".into(),
                    &felder.benutzer,
                    cx,
                ));
            formular = if jmap {
                formular.child(feld(
                    "Sitzungsadresse (leer = https://Server)".into(),
                    &felder.jmap_sitzung,
                    cx,
                ))
            } else {
                formular
                    .child(feld(
                        "SMTP-Server (leer = wie IMAP)".into(),
                        &felder.smtp_host,
                        cx,
                    ))
                    .child(feld("SMTP-Port (leer = 465)".into(), &felder.smtp_port, cx))
            };
            formular = formular
                .child(leise(
                    if jmap {
                        "Verschlüsselung: HTTPS."
                    } else {
                        "Senden: 465 mit TLS, 587 mit STARTTLS. Ohne Verschlüsselung meldet sich RustyMail nirgends an."
                    },
                    cx,
                ))
                .child(feld(
                    if neu {
                        "Passwort".into()
                    } else {
                        "Neues Passwort (leer = unverändert)".into()
                    },
                    &felder.passwort,
                    cx,
                ));

            if einstellungen.anmeldeart == Anmeldeart::XOauth2 {
                formular = formular.child(leise(
                "Dieses Konto meldet sich mit XOAUTH2 an. Das Passwortfeld nimmt dann ein Zugriffstoken.",
                cx,
            ));
            }
        }

        formular = formular.child(
            h_flex()
                .gap_2()
                .pt_2()
                .child(
                    Button::new("einst-speichern")
                        .primary()
                        .small()
                        .loading(einstellungen.laeuft)
                        .disabled(gesperrt)
                        .label(if neu { "Anlegen" } else { "Speichern" })
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.einstellungen_speichern(window, cx)
                        })),
                )
                .child(
                    Button::new("einst-pruefen")
                        .outline()
                        .small()
                        .loading(einstellungen.pruefung_laeuft)
                        .disabled(gesperrt || einstellungen.pruefung_laeuft)
                        .label("Verbindung prüfen")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.einstellungen_pruefen(window, cx)
                        })),
                )
                .child(
                    Button::new("einst-schliessen")
                        .ghost()
                        .small()
                        .label("Schliessen")
                        .on_click(
                            cx.listener(|dies, _, _window, cx| dies.einstellungen_schliessen(cx)),
                        ),
                ),
        );

        match &einstellungen.pruefung {
            Some(Gesundheit::Gut) => {
                formular =
                    formular.child(div().text_sm().text_color(theme.success).child(if jmap {
                        "✓ Anmeldung klappt."
                    } else {
                        "✓ Anmeldung klappt — Posteingang und Postausgang."
                    }));
            }
            Some(
                Gesundheit::Kaputt { grund }
                | Gesundheit::Wacklig { grund }
                | Gesundheit::AnmeldungNoetig { grund },
            ) => {
                formular = formular.child(
                    div()
                        .text_sm()
                        .whitespace_normal()
                        .text_color(theme.danger)
                        .child(format!("✗ {grund}")),
                );
            }
            Some(Gesundheit::Unbekannt) | None => {}
        }
        if let Some(hinweis) = &einstellungen.hinweis {
            formular = formular.child(div().text_sm().whitespace_normal().child(hinweis.clone()));
        }

        // Entfernen, mit Rückfrage
        if let Some(konto_id) = einstellungen.konto_id.clone() {
            let mut gefahr = v_flex()
                .gap_1()
                .mt_6()
                .pt_4()
                .border_t_1()
                .border_color(theme.border);
            if einstellungen.entfernen_frage {
                gefahr = gefahr
                    .child(div().text_sm().whitespace_normal().child(
                        "Wirklich entfernen? Die Kopie auf diesem Rechner und das gespeicherte \
                         Passwort werden gelöscht. Das Postfach auf dem Server bleibt, wie es ist.",
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("entfernen-ja")
                                    .danger()
                                    .small()
                                    .label("Ja, entfernen")
                                    .on_click(cx.listener(move |dies, _, window, cx| {
                                        dies.entfernen(konto_id.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("entfernen-nein")
                                    .ghost()
                                    .small()
                                    .label("Abbrechen")
                                    .on_click(cx.listener(|dies, _, _window, cx| {
                                        if let Some(einstellungen) = dies.einstellungen.as_mut() {
                                            einstellungen.entfernen_frage = false;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
            } else {
                gefahr = gefahr.child(
                    h_flex().child(
                        Button::new("entfernen")
                            .danger()
                            .small()
                            .label("Konto entfernen …")
                            .on_click(cx.listener(|dies, _, _window, cx| {
                                if let Some(einstellungen) = dies.einstellungen.as_mut() {
                                    einstellungen.entfernen_frage = true;
                                }
                                cx.notify();
                            })),
                    ),
                );
            }
            formular = formular.child(gefahr);
        }

        h_flex()
            .flex_1()
            .h_full()
            .items_start()
            // Mit den Bilderfreigaben kann die Spalte länger werden als das
            // Fenster.
            .child(
                div()
                    .id("einstellungen-liste")
                    .flex_shrink_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(liste.min_h_full()),
            )
            .child(
                div()
                    .id("einstellungen-formular")
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .child(formular),
            )
            .into_any_element()
    }
}

/// Ein Absatz als ein Text: der Text selbst, seine Hervorhebungen und die
/// Bereiche, die auf etwas verweisen.
type Zusammengesetzt = (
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
fn zusammensetzen(abschnitte: &[Abschnitt], verweisfarbe: Hsla) -> Zusammengesetzt {
    let mut text = String::new();
    let mut hervorhebungen = Vec::new();
    let mut verweise = Vec::new();

    for abschnitt in abschnitte {
        let anfang = text.len();
        text.push_str(&abschnitt.text);
        let bereich = anfang..text.len();
        if bereich.is_empty() {
            continue;
        }

        let mut stil = HighlightStyle::default();
        if abschnitt.fett {
            stil.font_weight = Some(FontWeight::BOLD);
        }
        if abschnitt.kursiv {
            stil.font_style = Some(FontStyle::Italic);
        }
        if let Some(ziel) = &abschnitt.verweis {
            stil.color = Some(verweisfarbe);
            stil.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(verweisfarbe),
                wavy: false,
            });
            verweise.push((bereich.clone(), ziel.clone()));
        }
        if stil != HighlightStyle::default() {
            hervorhebungen.push((bereich, stil));
        }
    }

    (text, hervorhebungen, verweise)
}

/// Alle Bildquellen einer HTML-Nachricht.
/// Ein fremdes Bild, das sich aus dem Netz holen liesse. Nur das zählt als
/// „externes Bild nicht geladen": Outlook mobil schickt etwa
/// `blob:outlook-mobile-compose:///…` — ein Verweis in den Speicher des
/// Telefons, das die Mail geschrieben hat. Den lädt kein Programm, und
/// „Bilder laden" würde etwas versprechen, das nicht kommt (#11546).
fn aus_dem_netz(quelle: &str) -> bool {
    let klein = quelle.trim_start().to_ascii_lowercase();
    klein.starts_with("https://") || klein.starts_with("http://")
}

fn bildquellen(nachricht: &NachrichtAnsicht) -> Vec<String> {
    match &nachricht.koerper {
        mail_core::Koerper::Html { dokument, .. } => dokument
            .bloecke
            .iter()
            .filter_map(|block| match block {
                Block::Bild { quelle, .. } if !quelle.trim().is_empty() => Some(quelle.clone()),
                _ => None,
            })
            .collect(),
        mail_core::Koerper::Text { .. } => Vec::new(),
    }
}

/// Eine Kachel aus der Originalansicht als Bild für GPUI. GPUI will BGRA,
/// vello liefert RGBA — also die Kanäle tauschen. Die Pixel sind deckend,
/// vormultipliziert oder nicht macht damit keinen Unterschied.
fn kachelbild(kachel: &mail_html::Kachel) -> Arc<RenderImage> {
    let mut bgra = kachel.rgba.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let puffer = image::RgbaImage::from_raw(kachel.breite, kachel.hoehe, bgra)
        .unwrap_or_else(|| image::RgbaImage::new(kachel.breite.max(1), kachel.hoehe.max(1)));
    Arc::new(RenderImage::new(vec![image::Frame::new(puffer)]))
}

/// Die Bilder einer alten Darstellung aus dem Grafikspeicher nehmen. GPUI
/// hält jedes `RenderImage` im Atlas, bis man es ausdrücklich freigibt —
/// sonst wächst er bei jedem Ziehen am Fenster um eine ganze Mail.
fn bilder_freigeben(gezeichnet: Option<Gezeichnet>, window: &mut Window, cx: &mut App) {
    for (_, _, _, bild) in gezeichnet
        .into_iter()
        .flat_map(|gezeichnet| gezeichnet.kacheln)
    {
        cx.drop_image(bild, Some(window));
    }
}

fn bildformat(medientyp: &str) -> Option<ImageFormat> {
    Some(match medientyp.to_ascii_lowercase().as_str() {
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
fn zeilengruppen(text: &str) -> Vec<(bool, Vec<&str>)> {
    let mut gruppen: Vec<(bool, Vec<&str>)> = Vec::new();
    for zeile in text.trim_end().lines() {
        let zitat = zeile.trim_start().starts_with('>');
        match gruppen.last_mut() {
            Some((art, zeilen)) if *art == zitat => zeilen.push(zeile),
            // Eine leere Zeile mitten im Zitat beendet es nicht.
            Some((true, zeilen)) if zeile.trim().is_empty() => zeilen.push(zeile),
            _ => gruppen.push((zitat, vec![zeile])),
        }
    }
    for (_, zeilen) in &mut gruppen {
        while zeilen.last().is_some_and(|zeile| zeile.trim().is_empty()) {
            zeilen.pop();
        }
        while zeilen.first().is_some_and(|zeile| zeile.trim().is_empty()) {
            zeilen.remove(0);
        }
    }
    gruppen.retain(|(_, zeilen)| !zeilen.is_empty());
    gruppen
}

/// Adressen in einem Text als Verweise markieren.
fn verweise_finden(text: &str) -> Vec<Abschnitt> {
    let mut abschnitte = Vec::new();
    let mut rest = text;
    while let Some(anfang) = ["https://", "http://", "mailto:"]
        .iter()
        .filter_map(|praefix| rest.find(praefix))
        .min()
    {
        if anfang > 0 {
            abschnitte.push(Abschnitt {
                text: rest[..anfang].to_owned(),
                fett: false,
                kursiv: false,
                verweis: None,
            });
        }
        let ab = &rest[anfang..];
        let mut laenge = ab
            .find(|zeichen: char| zeichen.is_whitespace() || matches!(zeichen, '<' | '>' | '"'))
            .unwrap_or(ab.len());
        // Satzzeichen am Ende gehören zum Satz, nicht zur Adresse.
        while laenge > 0 && ab[..laenge].ends_with(['.', ',', ';', ':', ')', '!', '?']) {
            laenge -= 1;
        }
        let adresse = &ab[..laenge];
        abschnitte.push(Abschnitt {
            text: adresse.to_owned(),
            fett: false,
            kursiv: false,
            verweis: Some(adresse.to_owned()),
        });
        rest = &ab[laenge..];
        if laenge == 0 {
            abschnitte.push(Abschnitt {
                text: rest.to_owned(),
                fett: false,
                kursiv: false,
                verweis: None,
            });
            return abschnitte;
        }
    }
    if !rest.is_empty() {
        abschnitte.push(Abschnitt {
            text: rest.to_owned(),
            fett: false,
            kursiv: false,
            verweis: None,
        });
    }
    abschnitte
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
/// Welche zugeklappten Nachrichten als „N weitere“ zusammengefasst stehen:
/// in einer Strecke zugeklappter Nachrichten nach der ersten alle bis auf
/// die letzten beiden — und nur, wenn es mindestens zwei sind. Die erste
/// bleibt sichtbar (wie fing es an?), die letzten beiden vor dem Offenen
/// auch (worauf antwortet das?).
fn buendel(
    nachrichten: &[NachrichtAnsicht],
    aufgeklappt: &HashSet<String>,
) -> Option<std::ops::Range<usize>> {
    let mut start = None;
    for (stelle, nachricht) in nachrichten.iter().enumerate().skip(1) {
        let zu = !aufgeklappt.contains(&nachricht.id);
        match (zu, start) {
            (true, None) => start = Some(stelle),
            (false, Some(anfang)) => {
                if stelle - anfang >= 4 {
                    return Some(anfang..stelle - 2);
                }
                start = None;
            }
            _ => {}
        }
    }
    let anfang = start?;
    (nachrichten.len() - anfang >= 4).then(|| anfang..nachrichten.len() - 2)
}

/// Die gefalteten Fassungen einer HTML-Mail als Dokument (schlichte
/// Ansicht): ohne Verlauf, ohne Verlauf und Signatur.
fn gefaltete_dokumente(
    nachrichten: &[NachrichtAnsicht],
) -> HashMap<String, (Option<Dokument>, Option<Dokument>)> {
    nachrichten
        .iter()
        .filter(|nachricht| matches!(nachricht.koerper, mail_core::Koerper::Html { .. }))
        .filter_map(|nachricht| {
            let faltung = nachricht.faltung.as_ref()?;
            let zerlegt =
                |html: &Option<String>| html.as_deref().map(mail_core::dokument::aus_html);
            Some((
                nachricht.id.clone(),
                (
                    zerlegt(&faltung.ohne_verlauf),
                    zerlegt(&faltung.ohne_signatur),
                ),
            ))
        })
        .collect()
}

fn nachrichten_nachziehen(
    offen: &mut Vec<NachrichtAnsicht>,
    frisch: Vec<NachrichtAnsicht>,
) -> Vec<String> {
    let bleibt = |id: &str| frisch.iter().any(|nachricht| nachricht.id == id);
    if !offen.is_empty() && !offen.iter().any(|nachricht| bleibt(&nachricht.id)) {
        return Vec::new();
    }
    offen.retain(|nachricht| bleibt(&nachricht.id));
    let mut neue = Vec::new();
    for nachricht in frisch {
        match offen.iter_mut().find(|alte| alte.id == nachricht.id) {
            Some(alte) => {
                alte.ungelesen = nachricht.ungelesen;
                // Eine neue Nachricht kann belegen, was vorher nicht belegt
                // war; die Faltung rechnet der Kern über das ganze Gespräch.
                alte.faltung = nachricht.faltung;
                alte.antwort_auf = nachricht.antwort_auf;
            }
            None => {
                neue.push(nachricht.id.clone());
                offen.push(nachricht);
            }
        }
    }
    // Eigene Antworten aus „Gesendet“ kommen oft erst nach, sind aber älter
    // als die letzte Nachricht. Stabil: Gleiche Zeiten behalten ihre Folge.
    offen.sort_by_key(|nachricht| nachricht.gesendet_am);
    neue
}

/// Worauf „Antworten“ sich bezieht: die letzte aufgeklappte Nachricht; sind
/// alle zu, die letzte.
fn antwortziel<'a>(
    nachrichten: &'a [NachrichtAnsicht],
    aufgeklappt: &HashSet<String>,
) -> Option<&'a NachrichtAnsicht> {
    nachrichten
        .iter()
        .rev()
        .find(|nachricht| aufgeklappt.contains(&nachricht.id))
        .or_else(|| nachrichten.last())
}

/// Derselbe Treffer: dasselbe Gespräch im selben Ordner.
fn selber_treffer(a: &Suchtreffer, b: &Suchtreffer) -> bool {
    a.ordner_id == b.ordner_id && a.zeile.thread_id == b.zeile.thread_id
}

/// Führt eine offene Trefferliste mit einer neuen Suche zusammen: Inhalt
/// aus der neuen, Reihenfolge der schon gezeigten aus der alten. Neue
/// Treffer kommen nach Datum dazu — frische Post also oben.
fn treffer_zusammenfuehren(alt: &[Suchtreffer], neu: Vec<Suchtreffer>) -> Vec<Suchtreffer> {
    let (mut bekannte, dazu): (Vec<_>, Vec<_>) = neu
        .into_iter()
        .partition(|treffer| alt.iter().any(|alter| selber_treffer(alter, treffer)));

    // Das Datum, unter dem ein Treffer dort steht, wo er steht. Kam in sein
    // Gespräch gerade Post, ist sein eigenes jünger als sein Platz.
    let mut liste: Vec<(i64, Suchtreffer)> = Vec::with_capacity(bekannte.len() + dazu.len());
    for alter in alt {
        if let Some(stelle) = bekannte.iter().position(|t| selber_treffer(alter, t)) {
            liste.push((
                alter.zeile.letzte_nachricht_am,
                bekannte.swap_remove(stelle),
            ));
        }
    }
    for treffer in dazu {
        let datum = treffer.zeile.letzte_nachricht_am;
        let stelle = liste
            .iter()
            .position(|(platz, _)| *platz < datum)
            .unwrap_or(liste.len());
        liste.insert(stelle, (datum, treffer));
    }
    liste.into_iter().map(|(_, treffer)| treffer).collect()
}

/// Um wie viele Zeilen der Treffer an der Stelle `oberster` gewandert ist.
/// Gibt es ihn nicht mehr, zählt der nächste darunter, der noch da ist.
fn zeilen_verschoben(alt: &[Suchtreffer], neu: &[Suchtreffer], oberster: usize) -> isize {
    (oberster..alt.len())
        .find_map(|stelle| {
            neu.iter()
                .position(|treffer| selber_treffer(treffer, &alt[stelle]))
                // Der nächste rückt an die Stelle des verschwundenen.
                .map(|jetzt| jetzt as isize - oberster as isize)
        })
        .unwrap_or(0)
}

fn name_oder_adresse(adresse: &Adresse) -> String {
    adresse
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| adresse.adresse.clone())
}

/// Das volle Datum für den Kopf einer geöffneten Nachricht.
fn zeitpunkt_lang(millisekunden: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_millis_opt(millisekunden)
        .single()
        .map(|zeit| zeit.format("%d.%m.%Y, %H:%M").to_string())
        .unwrap_or_default()
}

/// Der Download-Ordner aus `user-dirs.dirs`, sonst `~/Downloads`.
fn downloadordner() -> PathBuf {
    let heim = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
    let konfiguration = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| heim.join(".config"))
        .join("user-dirs.dirs");
    if let Ok(inhalt) = std::fs::read_to_string(konfiguration) {
        for zeile in inhalt.lines() {
            if let Some(wert) = zeile.trim().strip_prefix("XDG_DOWNLOAD_DIR=") {
                let wert = wert.trim().trim_matches('"');
                let pfad = match wert.strip_prefix("$HOME") {
                    Some(rest) => heim.join(rest.trim_start_matches('/')),
                    None => PathBuf::from(wert),
                };
                if pfad.is_absolute() {
                    return pfad;
                }
            }
        }
    }
    heim.join("Downloads")
}

/// Geöffnete Anhänge. Auf dem Mac unter `~/Library/Caches`, wo das System
/// selbst aufräumen darf.
fn zwischenspeicher() -> PathBuf {
    std::env::var("XDG_CACHE_HOME")
        .map(|basis| PathBuf::from(basis).join("rustymail"))
        .unwrap_or_else(|_| {
            let heim = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
            if cfg!(target_os = "macos") {
                heim.join("Library/Caches/RustyMail")
            } else {
                heim.join(".cache/rustymail")
            }
        })
        .join("anhaenge")
}

/// Ein Ordnername aus einer Kennung, die Schrägstriche enthält.
fn ordnername(kennung: &str) -> String {
    kennung
        .chars()
        .map(|zeichen| {
            if zeichen.is_ascii_alphanumeric() || zeichen == '-' {
                zeichen
            } else {
                '_'
            }
        })
        .take(96)
        .collect()
}

/// „datei.pdf" — oder „datei (2).pdf", wenn es die schon gibt. Nichts wird
/// überschrieben.
fn freier_name(ordner: &Path, dateiname: &str) -> PathBuf {
    let erster = ordner.join(dateiname);
    if !erster.exists() {
        return erster;
    }
    let (stamm, endung) = match dateiname.rsplit_once('.') {
        Some((stamm, endung)) if !stamm.is_empty() => (stamm, format!(".{endung}")),
        _ => (dateiname, String::new()),
    };
    (2..)
        .map(|nummer| ordner.join(format!("{stamm} ({nummer}){endung}")))
        .find(|pfad| !pfad.exists())
        .unwrap_or(erster)
}

/// Systemordner heißen bei jedem Anbieter anders („Sent Items", „Gesendete
/// Objekte", „[Gmail]/Sent Mail"). Die App nennt sie einheitlich; nur
/// eigene Ordner behalten ihren Namen.
fn ordner_anzeigename(ordner: &OrdnerAnsicht) -> String {
    mail_core::ordner_anzeigename(ordner.rolle.clone(), ordner.beschriftung.clone())
}

fn ordner_symbol(rolle: &Ordnerrolle) -> Symbol {
    match rolle {
        Ordnerrolle::Eingang => Symbol::Inbox,
        Ordnerrolle::Entwuerfe => Symbol::FilePen,
        Ordnerrolle::Gesendet => Symbol::Send,
        Ordnerrolle::Archiv => Symbol::Archive,
        Ordnerrolle::Spam => Symbol::OctagonAlert,
        Ordnerrolle::Papierkorb => Symbol::Trash,
        Ordnerrolle::Schlummern => Symbol::AlarmClock,
        Ordnerrolle::Sonstiger => Symbol::Folder,
    }
}

fn ordner_rang(rolle: &Ordnerrolle) -> u8 {
    match rolle {
        Ordnerrolle::Eingang => 0,
        Ordnerrolle::Entwuerfe => 1,
        Ordnerrolle::Gesendet => 2,
        Ordnerrolle::Archiv => 3,
        Ordnerrolle::Schlummern => 4,
        Ordnerrolle::Spam => 5,
        Ordnerrolle::Papierkorb => 6,
        Ordnerrolle::Sonstiger => 7,
    }
}

/// Ein Knopf nur mit Symbol, für Werkzeugleisten. Die Beschriftung steht im
/// Hinweis, der beim Darüberfahren erscheint.
fn werkzeug(id: impl Into<ElementId>, symbol: Symbol, hinweis: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(symbol)
        .tooltip(hinweis)
}

/// Das Absenderbild: Initialen im Kreis. Die Farbe folgt aus dem Namen, damit
/// derselbe Absender im ganzen Verlauf dieselbe hat und zwei verschiedene
/// sich auf einen Blick unterscheiden.
fn absenderbild(name: &str, groesse: f32, dunkel: bool) -> Div {
    let initialen: String = name
        .split(|zeichen: char| zeichen.is_whitespace() || zeichen == '.' || zeichen == '@')
        .filter_map(|teil| teil.chars().find(|zeichen| zeichen.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    let ton = name.bytes().fold(0u32, |summe, byte| {
        summe.wrapping_mul(31).wrapping_add(byte as u32)
    }) % 360;
    let ton = ton as f32 / 360.0;
    div()
        .size(px(groesse))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        // Dunkel: tiefer Kreis, helle Schrift. Hell umgekehrt — ein
        // blasser Kreis mit kräftiger Schrift im selben Ton.
        .when(dunkel, |bild| {
            bild.bg(hsla(ton, 0.38, 0.30, 1.0))
                .text_color(hsla(ton, 0.70, 0.86, 1.0))
        })
        .when(!dunkel, |bild| {
            bild.bg(hsla(ton, 0.55, 0.88, 1.0))
                .text_color(hsla(ton, 0.60, 0.25, 1.0))
        })
        .text_size(px(groesse * 0.38))
        .font_weight(FontWeight::SEMIBOLD)
        .child(initialen)
}

/// Ein senkrechter Strich zwischen Gruppen einer Werkzeugleiste.
fn trennstrich(cx: &App) -> Div {
    div().mx_1().w(px(1.0)).h(px(18.0)).bg(cx.theme().border)
}

fn ueberschrift(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Textstücke aus der Suche als ein Text mit Hervorhebungen. Die Bereiche
/// rechnet erst die Oberfläche aus — in Bytes, wie GPUI sie will; über die
/// Grenze zum Kern gehen nur Stücke.
fn hervorgehoben(stuecke: &[Textstueck], stil: HighlightStyle) -> StyledText {
    let mut text = String::new();
    let mut bereiche = Vec::new();
    for stueck in stuecke {
        let anfang = text.len();
        text.push_str(&stueck.text);
        if stueck.hervorgehoben {
            bereiche.push((anfang..text.len(), stil));
        }
    }
    StyledText::new(text).with_highlights(bereiche)
}

/// „Du“ an eigenen Nachrichten — in der Farbe, die in dieser App „eigen
/// oder gewählt“ heisst.
fn du_marke(cx: &App) -> Div {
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
fn bezugsmarke(text: String, cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .gap_1()
        .items_center()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(Symbol::Reply).xsmall())
        .child(text)
}

fn leise(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Lange Adressen kürzen, damit eine Zeile eine Zeile bleibt.
fn kurz(text: &str) -> String {
    if text.chars().count() <= 48 {
        return text.to_owned();
    }
    let anfang: String = text.chars().take(45).collect();
    format!("{anfang}…")
}

/// Bytes so schreiben, wie ein Mensch sie liest.
fn groesse_lesbar(bytes: u64) -> String {
    match bytes {
        0..=999 => format!("{bytes} B"),
        1_000..=999_999 => format!("{:.1} kB", bytes as f64 / 1_000.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// Unix-Millisekunden als lokale Zeit. Heute nur die Uhrzeit, in diesem Jahr
/// Tag und Monat, davor das ganze Datum — so hält eine dichte Liste mehr
/// Zeilen, ohne Information zu verlieren.
fn zeitpunkt(millisekunden: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};

    let Some(zeit) = Local.timestamp_millis_opt(millisekunden).single() else {
        return String::new();
    };
    let heute = Local::now();

    if zeit.date_naive() == heute.date_naive() {
        zeit.format("%H:%M").to_string()
    } else if zeit.year() == heute.year() {
        zeit.format("%d.%m. %H:%M").to_string()
    } else {
        zeit.format("%d.%m.%Y").to_string()
    }
}

/// Ein Listenpunkt der schlichten Ansicht: Zeichen, daneben der Text.
///
/// `min_w_0` ist der Punkt: Ohne es wird ein Kind einer Flex-Zeile nie
/// schmaler als sein Text in EINER Zeile, und der läuft rechts hinaus.
fn listenzeile(zeichen: String, ebene: f32, text: impl IntoElement) -> Div {
    h_flex()
        .items_start()
        .gap_1p5()
        .ml(px(12.0 * ebene))
        .child(div().flex_shrink_0().child(zeichen))
        .child(div().flex_1().min_w_0().child(text))
}

/// Bis zu so vielen Zeichen behält eine Tabellenzelle ihre eigene Breite.
const KURZE_ZELLE: usize = 24;

/// Eine Tabellenzeile der schlichten Ansicht. Kurze Zellen („40 €“) bleiben,
/// wie breit sie sind; lange teilen sich den Rest und brechen darin um. Passt
/// auch das nicht nebeneinander, rutschen Zellen in die nächste Zeile.
fn tabellenzeile(zellen: &[String], kopfzeile: bool) -> Div {
    let mut zeile = h_flex().items_start().flex_wrap().gap_x_3();
    for zelle in zellen {
        let kurz = zelle.chars().count() <= KURZE_ZELLE;
        zeile = zeile.child(
            div()
                .max_w_full()
                .map(|zelle| {
                    if kurz {
                        zelle.flex_shrink_0()
                    } else {
                        zelle.flex_1().min_w(px(160.0))
                    }
                })
                .when(kopfzeile, |zelle| zelle.font_weight(FontWeight::BOLD))
                .child(zelle.clone()),
        );
    }
    zeile
}

/// Der Auftrag an den Zeichner für die Originalansicht einer Mail.
fn original_auftrag(
    html: String,
    breite: f32,
    skala: f32,
    bilder: HashMap<String, Arc<Vec<u8>>>,
    dunkel: bool,
    mailschrift: &mail_html::Vorgabeschrift,
) -> mail_html::Auftrag {
    mail_html::Auftrag {
        html: Arc::from(html),
        breite,
        skala,
        bilder,
        dunkel,
        // Abstand zur Kante der Spalte wie im Webmailer (#11580).
        rand: mail_html::RAND,
        // Die Wahl aus den Einstellungen (#11585).
        vorgabeschrift: mailschrift.clone(),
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
fn datenverzeichnis() -> String {
    std::env::var("XDG_DATA_HOME")
        .map(|basis| format!("{basis}/rustymail"))
        .unwrap_or_else(|_| {
            let heim = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
            if cfg!(target_os = "macos") {
                format!("{heim}/Library/Application Support/RustyMail")
            } else {
                format!("{heim}/.local/share/rustymail")
            }
        })
}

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
    fn jede_taste_laesst_sich_binden() {
        assert_eq!(postfach_tasten().len(), 4);
        assert!(editor::tasten().len() >= 45);
        assert_eq!(
            strg!("f"),
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            }
        );
        assert_eq!(
            taste!("B"),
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
    fn nur_http_bilder_gelten_als_aus_dem_netz_ladbar() {
        for quelle in ["https://x.de/a.png", "HTTP://x.de/a.png", " http://x.de/a"] {
            assert!(aus_dem_netz(quelle), "{quelle}");
        }
        for quelle in [
            "blob:outlook-mobile-compose:///81a5c298",
            "cid:logo@x",
            "data:image/png;base64,iVBO",
            "file:///C:/Users/x/bild.png",
            "Signatur-Dateien/image001.png",
            "",
        ] {
            assert!(!aus_dem_netz(quelle), "{quelle}");
        }
    }

    /// Die Schriftwahl aus den Einstellungen geht mit jedem Auftrag an den
    /// Zeichner (#11585).
    #[test]
    fn original_auftrag_traegt_die_mailschrift() {
        let vorgabe = mail_html::Vorgabeschrift {
            gattung: mail_html::Gattung::MitSerifen,
            schrift: Some("Noto Serif".to_owned()),
        };
        let auftrag = original_auftrag(
            "<p>x</p>".to_owned(),
            300.0,
            1.0,
            HashMap::new(),
            false,
            &vorgabe,
        );
        assert_eq!(auftrag.vorgabeschrift, vorgabe);
        assert_eq!(auftrag.rand, mail_html::RAND);
    }

    #[test]
    fn farbmodus_uebersteht_speichern_und_lesen() {
        let ordner =
            std::env::temp_dir().join(format!("rustymail-farbmodus-{}", std::process::id()));
        let datei = ordner.join("tief").join("darstellung");
        // Erster Start: nichts gespeichert.
        assert_eq!(Farbmodus::lesen_aus(&datei), Farbmodus::System);
        for (modus, _) in Farbmodus::ALLE {
            modus.speichern_in(&datei).unwrap();
            assert_eq!(Farbmodus::lesen_aus(&datei), modus);
        }
        assert!(!datei.with_extension("neu").exists());
        std::fs::write(&datei, "lila").unwrap();
        assert_eq!(Farbmodus::lesen_aus(&datei), Farbmodus::System);
        std::fs::remove_dir_all(&ordner).unwrap();
    }

    #[test]
    fn farbmodus_folgt_dem_system_nur_wenn_gewaehlt() {
        use WindowAppearance::{Dark, Light};
        assert_eq!(Farbmodus::Hell.aufgeloest(Dark), ThemeMode::Light);
        assert_eq!(Farbmodus::Dunkel.aufgeloest(Light), ThemeMode::Dark);
        assert_eq!(Farbmodus::System.aufgeloest(Light), ThemeMode::Light);
        assert_eq!(Farbmodus::System.aufgeloest(Dark), ThemeMode::Dark);
    }

    fn nachricht(id: &str, ungelesen: bool) -> NachrichtAnsicht {
        NachrichtAnsicht {
            id: id.to_owned(),
            thread_id: "t".into(),
            betreff: "Angebot".into(),
            von: Adresse {
                name: None,
                adresse: "a@beispiel.de".into(),
            },
            an: Vec::new(),
            kopie: Vec::new(),
            blindkopie: Vec::new(),
            gesendet_am: 0,
            ungelesen,
            koerper: mail_core::Koerper::Text {
                inhalt: format!("Text {id}"),
            },
            anhaenge: Vec::new(),
            von_mir: false,
            antwort_auf: None,
            faltung: None,
        }
    }

    fn kennungen(nachrichten: &[NachrichtAnsicht]) -> Vec<&str> {
        nachrichten.iter().map(|n| n.id.as_str()).collect()
    }

    fn faden(anzahl: usize) -> Vec<NachrichtAnsicht> {
        (1..=anzahl)
            .map(|stelle| nachricht(&stelle.to_string(), false))
            .collect()
    }

    fn offen(kennungen: &[&str]) -> HashSet<String> {
        kennungen.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn zwischen_der_ersten_und_den_letzten_beiden_wird_gebuendelt() {
        // 1 zu · 2 3 4 5 gebündelt · 6 7 zu · 8 offen
        assert_eq!(buendel(&faden(8), &offen(&["8"])), Some(1..5));
    }

    /// Gegenprobe: Zwei oder drei Zugeklappte sind schneller gelesen als
    /// ein Bündel aufgemacht.
    #[test]
    fn kurze_strecken_bleiben_einzeln() {
        assert_eq!(buendel(&faden(4), &offen(&["4"])), None);
        assert_eq!(buendel(&faden(5), &offen(&["5"])), None);
        assert_eq!(buendel(&faden(6), &offen(&["6"])), Some(1..3));
    }

    /// Eine offene (ungelesene) Nachricht in der Mitte teilt die Strecke:
    /// Sie bleibt sichtbar, gebündelt wird nur davor.
    #[test]
    fn eine_offene_nachricht_unterbricht_das_buendel() {
        let nachrichten = faden(10);
        assert_eq!(buendel(&nachrichten, &offen(&["7", "10"])), Some(1..4));
        assert_eq!(buendel(&nachrichten, &offen(&["4", "10"])), Some(4..7));
    }

    #[test]
    fn eine_eigene_antwort_aus_gesendet_rueckt_an_ihre_stelle() {
        let mit_zeit = |id: &str, zeit: i64| NachrichtAnsicht {
            gesendet_am: zeit,
            ..nachricht(id, false)
        };
        let mut offen = vec![mit_zeit("1", 10), mit_zeit("3", 30)];
        let neue = nachrichten_nachziehen(
            &mut offen,
            vec![mit_zeit("1", 10), mit_zeit("2", 20), mit_zeit("3", 30)],
        );
        assert_eq!(neue, ["2"]);
        assert_eq!(kennungen(&offen), ["1", "2", "3"]);
    }

    /// Die Faltung rechnet der Kern über das ganze Gespräch; kommt eine
    /// Nachricht dazu, kann sich die einer alten ändern.
    #[test]
    fn eine_neue_faltung_ersetzt_die_alte() {
        let mut offen = vec![nachricht("1", false)];
        let faltung = mail_core::Faltung {
            ohne_verlauf: Some("kurz".into()),
            zitierte: 1,
            ..Default::default()
        };
        let frisch = NachrichtAnsicht {
            faltung: Some(faltung.clone()),
            ..nachricht("1", false)
        };
        nachrichten_nachziehen(&mut offen, vec![frisch]);
        assert_eq!(offen[0].faltung, Some(faltung));
    }

    #[test]
    fn neue_nachricht_kommt_ungelesen_ans_ende_des_offenen_gespraechs() {
        let mut offen = vec![nachricht("1", false), nachricht("3", false)];
        // Der Kern sortiert nach Datum: „2“ trägt ein älteres als „3“.
        let neue = nachrichten_nachziehen(
            &mut offen,
            vec![
                nachricht("1", false),
                nachricht("2", true),
                nachricht("3", false),
            ],
        );
        assert_eq!(neue, ["2"]);
        assert_eq!(kennungen(&offen), ["1", "3", "2"]);
        assert!(offen[2].ungelesen);
        assert!(!offen[0].ungelesen && !offen[1].ungelesen);

        // Ein zweites Mal dasselbe: nichts Neues, nichts verrückt.
        let frisch = offen.clone();
        assert!(nachrichten_nachziehen(&mut offen, frisch).is_empty());
        assert_eq!(kennungen(&offen), ["1", "3", "2"]);
    }

    #[test]
    fn flaggen_ziehen_nach_und_verschwundene_fallen_raus() {
        let mut offen = vec![nachricht("1", false), nachricht("2", true)];
        nachrichten_nachziehen(&mut offen, vec![nachricht("2", false)]);
        assert_eq!(kennungen(&offen), ["2"]);
        assert!(!offen[0].ungelesen);

        // Das ganze Gespräch ist weg: Der Text unter dem Blick bleibt.
        assert!(nachrichten_nachziehen(&mut offen, Vec::new()).is_empty());
        assert_eq!(kennungen(&offen), ["2"]);
    }

    #[test]
    fn antworten_meint_die_letzte_aufgeklappte_nicht_die_ungesehene() {
        let nachrichten = [
            nachricht("1", false),
            nachricht("2", false),
            nachricht("3", true),
        ];
        let ziel = |offen: &[&str]| {
            let offen: HashSet<String> = offen.iter().map(|id| id.to_string()).collect();
            antwortziel(&nachrichten, &offen).map(|n| n.id.clone())
        };
        assert_eq!(ziel(&["1", "2"]).as_deref(), Some("2"));
        assert_eq!(ziel(&["2", "3"]).as_deref(), Some("3"));
        assert_eq!(ziel(&[]).as_deref(), Some("3"));
    }

    fn treffer(thread: &str, datum: i64) -> Suchtreffer {
        Suchtreffer {
            ordner_id: "k/INBOX".into(),
            ordner_pfad: "INBOX".into(),
            betreff: Vec::new(),
            zeile: ThreadZeile {
                thread_id: thread.to_owned(),
                betreff: String::new(),
                beteiligte: Vec::new(),
                vorschau: String::new(),
                letzte_nachricht_am: datum,
                anzahl: 1,
                ungelesen: false,
                markiert: false,
                hat_anhang: false,
                schlummert_bis: None,
                absenderbild: None,
            },
            ausschnitt: Vec::new(),
        }
    }

    fn gespraeche(treffer: &[Suchtreffer]) -> Vec<&str> {
        treffer.iter().map(|t| t.zeile.thread_id.as_str()).collect()
    }

    #[test]
    fn neue_treffer_nach_datum_bestehende_bleiben_stehen() {
        let alt = [treffer("a", 50), treffer("b", 40), treffer("c", 30)];
        // „c“ bekam eine Antwort und stünde jetzt vorn, „neu“ ist frisch,
        // „alt“ wurde nachträglich gefunden, „b“ ist gelöscht.
        let liste = treffer_zusammenfuehren(
            &alt,
            vec![
                treffer("neu", 70),
                treffer("c", 60),
                treffer("a", 50),
                treffer("alt", 35),
            ],
        );
        assert_eq!(gespraeche(&liste), ["neu", "a", "alt", "c"]);
        assert_eq!(
            liste[3].zeile.letzte_nachricht_am, 60,
            "Inhalt ist der neue"
        );
    }

    #[test]
    fn dasselbe_gespraech_in_zwei_ordnern_bleiben_zwei_treffer() {
        let mut archiv = treffer("a", 50);
        archiv.ordner_id = "k/Archiv".into();
        let liste =
            treffer_zusammenfuehren(&[treffer("a", 50)], vec![archiv.clone(), treffer("a", 50)]);
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0].ordner_id, "k/INBOX");
    }

    #[test]
    fn bildlauf_folgt_dem_obersten_sichtbaren_treffer() {
        let alt = [treffer("a", 50), treffer("b", 40), treffer("c", 30)];
        let oben_dazu = [
            treffer("n", 60),
            treffer("a", 50),
            treffer("b", 40),
            treffer("c", 30),
        ];
        assert_eq!(zeilen_verschoben(&alt, &oben_dazu, 1), 1);
        let a_weg = [treffer("b", 40), treffer("c", 30)];
        assert_eq!(zeilen_verschoben(&alt, &a_weg, 1), -1);
        // Der oberste selbst ist weg: „c“ rückt an seine Stelle.
        let b_weg = [treffer("a", 50), treffer("c", 30)];
        assert_eq!(zeilen_verschoben(&alt, &b_weg, 1), 0);
        assert_eq!(zeilen_verschoben(&alt, &[], 1), 0);
    }

    fn abschnitt(text: &str, fett: bool, verweis: Option<&str>) -> Abschnitt {
        Abschnitt {
            text: text.to_owned(),
            fett,
            kursiv: false,
            verweis: verweis.map(str::to_owned),
        }
    }

    /// GPUI rechnet Bereiche in Bytes. Mit Umlauten vor einer Hervorhebung
    /// liegt eine Zählung in Zeichen mitten in einem Zeichen — dann zeichnet
    /// der Text nicht, oder die Hervorhebung sitzt verschoben.
    #[test]
    fn bereiche_zaehlen_in_bytes_auch_hinter_umlauten() {
        let farbe = Hsla::default();
        let (text, hervorhebungen, verweise) = zusammensetzen(
            &[
                abschnitt("Grüße an ", false, None),
                abschnitt("Jürgen", true, None),
                abschnitt(" — hier: ", false, None),
                abschnitt("Übersicht", false, Some("https://example.org/ü")),
            ],
            farbe,
        );

        assert_eq!(text, "Grüße an Jürgen — hier: Übersicht");
        assert_eq!(hervorhebungen.len(), 2, "fett und Verweis, sonst nichts");
        assert_eq!(&text[hervorhebungen[0].0.clone()], "Jürgen");
        assert_eq!(hervorhebungen[0].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(verweise.len(), 1);
        assert_eq!(&text[verweise[0].0.clone()], "Übersicht");
        assert_eq!(verweise[0].1, "https://example.org/ü");
    }

    #[test]
    fn leere_abschnitte_hinterlassen_keine_leeren_bereiche() {
        let (_, hervorhebungen, verweise) = zusammensetzen(
            &[
                abschnitt("", true, Some("x")),
                abschnitt("Text", false, None),
            ],
            Hsla::default(),
        );
        assert!(hervorhebungen.is_empty());
        assert!(verweise.is_empty());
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
    fn formular(protokoll: Protokoll) -> Formular {
        Formular {
            protokoll,
            verschluesselung: Verschluesselung::Tls,
            beschriftung: String::new(),
            absendername: "  ".into(),
            adresse: " post@beispiel.de ".into(),
            host: "mail.beispiel.de".into(),
            port: String::new(),
            benutzer: String::new(),
            passwort: "geheim".into(),
            smtp_host: "smtp.beispiel.de".into(),
            smtp_port: "465".into(),
            jmap_sitzung: String::new(),
        }
    }

    #[test]
    fn starttls_gilt_auch_auf_einem_eigenen_port_aber_nie_fuer_jmap() {
        let mut imap = formular(Protokoll::Imap);
        imap.verschluesselung = Verschluesselung::Starttls;
        imap.port = "3143".into();
        let entwurf = imap.zu_entwurf(Anmeldeart::Passwort).expect("Entwurf");
        assert_eq!(
            entwurf.verbindung.verschluesselung,
            Verschluesselung::Starttls
        );
        assert_eq!(entwurf.verbindung.port, 3143);

        let mut jmap = formular(Protokoll::Jmap);
        jmap.verschluesselung = Verschluesselung::Starttls;
        let entwurf = jmap.zu_entwurf(Anmeldeart::Passwort).expect("Entwurf");
        assert_eq!(entwurf.verbindung.verschluesselung, Verschluesselung::Tls);
    }

    #[test]
    fn jmap_konten_tragen_keine_smtp_angaben_und_nehmen_443() {
        let entwurf = formular(Protokoll::Jmap)
            .zu_entwurf(Anmeldeart::Passwort)
            .expect("Entwurf");
        assert_eq!(entwurf.verbindung.port, 443);
        assert_eq!(entwurf.verbindung.smtp_host, None);
        assert_eq!(entwurf.verbindung.smtp_port, None);
        assert_eq!(entwurf.absendername, None, "ein leerer Name ist keiner");
        assert_eq!(entwurf.verbindung.benutzer, "post@beispiel.de");
    }

    #[test]
    fn imap_konten_behalten_smtp_und_nehmen_993() {
        let entwurf = formular(Protokoll::Imap)
            .zu_entwurf(Anmeldeart::Passwort)
            .expect("Entwurf");
        assert_eq!(entwurf.verbindung.port, 993);
        assert_eq!(
            entwurf.verbindung.smtp_host.as_deref(),
            Some("smtp.beispiel.de")
        );
        assert_eq!(entwurf.verbindung.smtp_port, Some(465));
    }

    #[test]
    fn ein_kaputter_smtp_port_wird_gemeldet_statt_verschluckt() {
        let mut eingabe = formular(Protokoll::Imap);
        eingabe.smtp_port = "fünf".into();
        assert!(eingabe.zu_entwurf(Anmeldeart::Passwort).is_err());
    }

    #[test]
    fn zitierte_zeilen_bilden_gruppen_auch_ueber_leerzeilen() {
        let text = "Danke.\n\nAm Montag schrieb A:\n> erste\n>\n> zweite\n\n> dritte\nGruss";
        let gruppen = zeilengruppen(text);
        let arten: Vec<bool> = gruppen.iter().map(|(zitat, _)| *zitat).collect();
        assert_eq!(arten, [false, true, false]);
        assert_eq!(gruppen[1].1, ["> erste", ">", "> zweite", "", "> dritte"]);
        assert_eq!(gruppen[2].1, ["Gruss"]);
    }

    #[test]
    fn adressen_im_text_werden_verweise_ohne_satzzeichen() {
        let abschnitte =
            verweise_finden("Siehe https://beispiel.de/a?b=1. Oder mailto:x@y.de, danke");
        let verweise: Vec<&str> = abschnitte
            .iter()
            .filter_map(|abschnitt| abschnitt.verweis.as_deref())
            .collect();
        assert_eq!(verweise, ["https://beispiel.de/a?b=1", "mailto:x@y.de"]);
        let ganz: String = abschnitte
            .iter()
            .map(|abschnitt| abschnitt.text.as_str())
            .collect();
        assert_eq!(
            ganz,
            "Siehe https://beispiel.de/a?b=1. Oder mailto:x@y.de, danke"
        );
    }

    #[test]
    fn speichern_ueberschreibt_nichts() {
        let ordner = std::env::temp_dir().join(format!("rustymail-test-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).expect("ordner");
        assert_eq!(freier_name(&ordner, "a.pdf"), ordner.join("a.pdf"));
        std::fs::write(ordner.join("a.pdf"), b"x").expect("schreiben");
        assert_eq!(freier_name(&ordner, "a.pdf"), ordner.join("a (2).pdf"));
        std::fs::write(ordner.join("a (2).pdf"), b"x").expect("schreiben");
        assert_eq!(freier_name(&ordner, "a.pdf"), ordner.join("a (3).pdf"));
        std::fs::remove_dir_all(&ordner).ok();
    }

    #[test]
    #[ignore = "legt ein echtes Konto an — nur von Hand"]
    fn demo_konto_gegen_greenmail_anlegen() {
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: datenverzeichnis(),
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");

        laufzeit.block_on(async {
            // Vorhandene zuerst weg, sonst sammeln sich bei jedem Lauf neue.
            for konto in kern.konten().await.expect("lesen") {
                kern.konto_entfernen(konto.id).await.expect("entfernen");
            }

            // Jede Biene hat ihren eigenen GreenMail-Benutzer; ohne Angabe
            // der gemeinsame `test`.
            let benutzer =
                std::env::var("RUSTYMAIL_DEMO_BENUTZER").unwrap_or_else(|_| "test".to_owned());
            let id = kern
                .konto_anlegen(Kontoentwurf {
                    beschriftung: "GreenMail (lokal)".into(),
                    absendername: Some("Test Benutzer".into()),
                    adresse: format!("{benutzer}@localhost"),
                    protokoll: Protokoll::Imap,
                    verbindung: Verbindungsdaten {
                        host: "localhost".into(),
                        port: 3993,
                        benutzer: benutzer.clone(),
                        verschluesselung: Verschluesselung::Tls,
                        anmeldeart: mail_core::Anmeldeart::Passwort,
                        anbieter: None,
                        jmap_sitzung: None,
                        smtp_host: Some("localhost".into()),
                        smtp_port: Some(3465),
                    },
                    geheimnis: "geheim".into(),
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
    fn die_kette_der_oberflaeche_gegen_das_echte_verzeichnis() {
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: datenverzeichnis(),
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");

        laufzeit.block_on(async {
            let konten = kern.konten().await.expect("Konten");
            assert_eq!(konten.len(), 1, "erst `demo_konto…` laufen lassen");

            let ordner = kern.ordner(konten[0].id.clone()).await.expect("Ordner");
            let eingang = ordner
                .iter()
                .find(|o| o.rolle == Ordnerrolle::Eingang)
                .expect("Eingang");
            println!("Ordnerkennung: {}", eingang.id);

            kern.abgleichen(eingang.id.clone()).await.expect("Abgleich");

            let seite = kern
                .threads(eingang.id.clone(), None, 100)
                .await
                .expect("Gespräche");
            println!("Gespräche: {}", seite.zeilen.len());
            for zeile in &seite.zeilen {
                println!(
                    "  thread_id={:?} betreff={:?}",
                    zeile.thread_id, zeile.betreff
                );
            }

            let strang = seite.zeilen.first().expect("mindestens ein Gespräch");
            let nachrichten = kern
                .gespraech(eingang.id.clone(), strang.thread_id.clone())
                .await
                .expect("Gespräch");
            println!("Nachrichten im ersten Gespräch: {}", nachrichten.len());

            assert!(
                !nachrichten.is_empty(),
                "Das Gespräch {:?} im Ordner {:?} liefert nichts",
                strang.thread_id,
                eingang.id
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
    fn der_echte_tresor_schreibt_liest_und_loescht() {
        let tresor = Schluesselbund;
        let kennung = "probe:rustymail:test".to_owned();

        // Vorher sauber, auch wenn ein voriger Lauf abgebrochen ist.
        tresor.loesche(kennung.clone()).expect("vorher aufräumen");
        assert_eq!(tresor.lies(kennung.clone()).expect("lesen"), None);

        tresor
            .schreib(kennung.clone(), "geheim".to_owned())
            .expect("schreiben");
        assert_eq!(
            tresor.lies(kennung.clone()).expect("lesen"),
            Some("geheim".to_owned())
        );

        tresor.loesche(kennung.clone()).expect("löschen");
        assert_eq!(
            tresor.lies(kennung).expect("lesen"),
            None,
            "Der Eintrag ist nach dem Löschen noch da"
        );
    }
}
