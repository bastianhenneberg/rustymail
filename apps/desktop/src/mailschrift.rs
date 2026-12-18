//! Die Schrift für Mails ohne Schriftangabe — die Wahl in den Einstellungen
//! (#11585), wie in Thunderbird unter „Allgemein > Schriften“: eine Gattung
//! (Vorgabe serifenlos, wie Thunderbird), auf Wunsch eine bestimmte Schrift.
//!
//! Wie die Darstellung Sache des Geräts und der Oberfläche, nicht des Kontos
//! und nicht des Kerns: eine kleine Datei neben der Datenbank, keine
//! Wanderung. Erste Zeile die Gattung (`serifenlos`/`serif`), zweite die
//! Schrift — leer heisst „Systemstandard“.

use std::path::{Path, PathBuf};

use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::SelectState;
use gpui_kit::{App, AppContext, Entity, SharedString, Window};
use mail_html::{Gattung, Vorgabeschrift};

/// Der erste Eintrag der Schriftauswahl: keine bestimmte Schrift.
pub(crate) const SYSTEMSTANDARD: &str = "Systemstandard";

pub(crate) type Schriftauswahl = SelectState<SearchableVec<SharedString>>;

pub(crate) fn datei(datenverzeichnis: &str) -> PathBuf {
    Path::new(datenverzeichnis).join("mailschrift")
}

/// Keine Datei (erster Start) oder Unlesbares heisst: die Vorgabe,
/// serifenlos und ohne bestimmte Schrift.
pub(crate) fn lesen_aus(ziel: &Path) -> Vorgabeschrift {
    let Ok(inhalt) = std::fs::read_to_string(ziel) else {
        return Vorgabeschrift::default();
    };
    let mut zeilen = inhalt.lines();
    let gattung = match zeilen.next().map(str::trim) {
        Some("serif") => Gattung::MitSerifen,
        _ => Gattung::Serifenlos,
    };
    let schrift = zeilen
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    Vorgabeschrift { gattung, schrift }
}

/// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt die
/// alte Wahl stehen statt einer halben.
pub(crate) fn speichern_in(vorgabe: &Vorgabeschrift, ziel: &Path) -> std::io::Result<()> {
    if let Some(ordner) = ziel.parent() {
        std::fs::create_dir_all(ordner)?;
    }
    let gattung = match vorgabe.gattung {
        Gattung::Serifenlos => "serifenlos",
        Gattung::MitSerifen => "serif",
    };
    let schrift = vorgabe.schrift.as_deref().unwrap_or_default();
    let zwischen = ziel.with_extension("neu");
    std::fs::write(&zwischen, format!("{gattung}\n{schrift}\n"))?;
    std::fs::rename(zwischen, ziel)
}

/// Die Auswahl der installierten Schriften, „Systemstandard“ vorn, die
/// gespeicherte Schrift gewählt.
pub(crate) fn auswahl(
    vorgabe: &Vorgabeschrift,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Schriftauswahl> {
    let mut namen: Vec<SharedString> = vec![SYSTEMSTANDARD.into()];
    namen.extend(
        mail_html::installierte_schriften()
            .iter()
            .map(|name| SharedString::from(name.clone())),
    );
    let gewaehlt = vorgabe
        .schrift
        .as_deref()
        .and_then(|name| namen.iter().position(|eintrag| eintrag.as_ref() == name))
        .unwrap_or(0);
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(namen),
            Some(IndexPath::default().row(gewaehlt)),
            window,
            cx,
        )
        .searchable(true)
    })
}

/// Was die Auswahl meldet, als Schrift: „Systemstandard“ ist keine.
pub(crate) fn schrift_aus_auswahl(wert: Option<&SharedString>) -> Option<String> {
    wert.map(SharedString::to_string)
        .filter(|name| name != SYSTEMSTANDARD && !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailschrift_uebersteht_speichern_und_lesen() {
        let ordner =
            std::env::temp_dir().join(format!("rustymail-mailschrift-{}", std::process::id()));
        let ziel = datei(ordner.join("tief").to_str().unwrap());
        // Erster Start: nichts gespeichert, also wie Thunderbird.
        assert_eq!(lesen_aus(&ziel), Vorgabeschrift::default());
        assert_eq!(lesen_aus(&ziel).gattung, Gattung::Serifenlos);
        for vorgabe in [
            Vorgabeschrift {
                gattung: Gattung::MitSerifen,
                schrift: None,
            },
            Vorgabeschrift {
                gattung: Gattung::Serifenlos,
                schrift: Some("Noto Sans".to_owned()),
            },
            Vorgabeschrift::default(),
        ] {
            speichern_in(&vorgabe, &ziel).unwrap();
            assert_eq!(lesen_aus(&ziel), vorgabe);
        }
        assert!(!ziel.with_extension("neu").exists());
        std::fs::write(&ziel, "lila\n").unwrap();
        assert_eq!(lesen_aus(&ziel), Vorgabeschrift::default());
        std::fs::remove_dir_all(&ordner).unwrap();
    }

    #[test]
    fn systemstandard_ist_keine_schrift() {
        assert_eq!(schrift_aus_auswahl(None), None);
        assert_eq!(schrift_aus_auswahl(Some(&SYSTEMSTANDARD.into())), None);
        assert_eq!(
            schrift_aus_auswahl(Some(&"Inter".into())),
            Some("Inter".to_owned())
        );
    }
}
