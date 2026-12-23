//! Ein Gespräch als Verlauf (#11760): oben die älteste Nachricht, unten die
//! neueste, verbunden durch eine Linie, die durch die Absenderkreise läuft.
//! Wer will, dreht das um (#11775, [`TimeOrder`]): oben die neueste.
//! Wechselt der Tag, steht eine Zeile mit dem Datum auf der Linie; die
//! Nachrichten tragen dann nur noch die Uhrzeit.
//!
//! Hier steht, WAS in welcher Reihenfolge gezeigt wird und was offen ist —
//! als reine Funktionen, damit es ohne Fenster prüfbar bleibt. `main.rs`
//! zeichnet die Karten selbst und ruft für die Linie `rail`.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::MessageInfo;

/// Wo die Linie steht: Mitte des Absenderkreises (Rand 32 px + halber Kreis).
pub(crate) const LINE_X: f32 = 32.0 + crate::AVATAR / 2.0;
/// Wie breit sie ist.
const LINE_WIDTH: f32 = 2.0;
/// Höhe der Tageszeile; die Linie hat dort ihren Punkt in der Mitte.
const DAY_ROW: f32 = 32.0;

/// Which way a conversation runs from top to bottom (#11775). A choice per
/// device, like the colour mode: a small file next to the database, no
/// migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TimeOrder {
    /// The oldest message on top, the newest at the bottom — as before.
    #[default]
    OldestFirst,
    /// The newest message on top.
    NewestFirst,
}

impl TimeOrder {
    /// The choices as the settings show them.
    pub(crate) const ALL: [(TimeOrder, &'static str); 2] = [
        (TimeOrder::OldestFirst, "Älteste zuerst"),
        (TimeOrder::NewestFirst, "Neueste zuerst"),
    ];

    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("time_order")
    }

    /// No file (first start) or anything unreadable means the default.
    pub(crate) fn read_from(target: &Path) -> Self {
        match std::fs::read_to_string(target).as_deref().map(str::trim) {
            Ok("newest-first") => TimeOrder::NewestFirst,
            _ => TimeOrder::OldestFirst,
        }
    }

    /// Through a temporary file, like `mail_font::save_to`: if
    /// writing breaks off, the old choice stays instead of half a new one.
    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let word = match self {
            TimeOrder::OldestFirst => "oldest-first",
            TimeOrder::NewestFirst => "newest-first",
        };
        let temporary = target.with_extension("new");
        std::fs::write(&temporary, format!("{word}\n"))?;
        std::fs::rename(temporary, target)
    }
}

/// Ein Glied des Verlaufs, von oben nach unten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    /// Ein neuer Tag beginnt; der Zeitpunkt der ersten Nachricht darin.
    Day(i64),
    /// Zusammengefasste ältere Nachrichten (Stellen in `messages`).
    Bundle(Range<usize>),
    /// Eine Nachricht, offen oder zu (Stelle in `messages`).
    Card(usize),
}

/// Die Glieder, wie sie untereinander stehen. `bundled` ist der Bereich,
/// den `bundle` zusammenfasst, oder `None`. `order` says which way they
/// run: newest first walks the messages backwards, so a day line still
/// stands above its day (now above its newest message) and the bundle of
/// older messages ends up below the newer ones.
pub(crate) fn items(
    messages: &[MessageInfo],
    bundled: Option<Range<usize>>,
    order: TimeOrder,
) -> Vec<Item> {
    let mut items = Vec::with_capacity(messages.len() + 4);
    let mut last_day: Option<NaiveDate> = None;
    let in_order: Box<dyn Iterator<Item = (usize, &MessageInfo)>> = match order {
        TimeOrder::OldestFirst => Box::new(messages.iter().enumerate()),
        TimeOrder::NewestFirst => Box::new(messages.iter().enumerate().rev()),
    };
    for (position, message) in in_order {
        if let Some(range) = &bundled
            && range.contains(&position)
        {
            // Das Bündel steht an der Stelle der Nachricht darin, die zuerst
            // drankommt. It hides its days, so the card after it always gets
            // its day line — otherwise it would stand under the day line of
            // a day it does not belong to (#11775).
            let first_shown = match order {
                TimeOrder::OldestFirst => range.start,
                TimeOrder::NewestFirst => range.end - 1,
            };
            if position == first_shown {
                items.push(Item::Bundle(range.clone()));
            }
            last_day = None;
            continue;
        }
        let today = day_of(message.sent_at);
        if today.is_some() && today != last_day {
            items.push(Item::Day(message.sent_at));
        }
        last_day = today.or(last_day);
        items.push(Item::Card(position));
    }
    items
}

/// Was beim Öffnen offen ist: die neueste und die ungelesenen Nachrichten,
/// dazu, was jemand schon aufgeklappt hat und noch da ist. Was man kennt,
/// ist eine Zeile; was neu ist, liest man (Bastian, 19.12.2026).
pub(crate) fn open_on_opening(
    messages: &[MessageInfo],
    so_far: &HashSet<String>,
) -> HashSet<String> {
    let mut is_open: HashSet<String> = so_far
        .iter()
        .filter(|id| messages.iter().any(|message| &message.id == *id))
        .cloned()
        .collect();
    if let Some(newest) = messages.last() {
        is_open.insert(newest.id.clone());
    }
    is_open.extend(
        messages
            .iter()
            .filter(|message| message.unread)
            .map(|message| message.id.clone()),
    );
    is_open
}

/// Wohin die Ansicht beim Öffnen rollt (Stelle in `items`): zur ersten
/// ungelesenen Nachricht, sonst zur neuesten — dort, wo man weiterliest.
/// Steht direkt darüber ihr Tag, zu dem, damit das Datum mit im Bild ist.
///
/// "First" in the order shown: with the newest on top that is the topmost
/// unread one, so nothing unread sits above the place the view rolls to.
pub(crate) fn scroll_target_for(messages: &[MessageInfo], items: &[Item]) -> Option<usize> {
    let card = |item: &Item| match item {
        Item::Card(position) => Some(*position),
        _ => None,
    };
    let unread = items
        .iter()
        .position(|item| card(item).is_some_and(|position| messages[position].unread));
    let newest = || {
        let newest = messages.len().checked_sub(1)?;
        items.iter().position(|item| *item == Item::Card(newest))
    };
    let position = unread.or_else(newest)?;
    Some(
        match position.checked_sub(1).map(|preceding| &items[preceding]) {
            Some(Item::Day(_)) => position - 1,
            _ => position,
        },
    )
}

fn day_of(milliseconds: i64) -> Option<NaiveDate> {
    Local
        .timestamp_millis_opt(milliseconds)
        .single()
        .map(|time| time.date_naive())
}

/// „Heute“, „Gestern“, „Montag, 21. Dezember“; in einem anderen Jahr mit
/// Jahreszahl.
pub(crate) fn day_name(milliseconds: i64) -> String {
    let Some(date) = day_of(milliseconds) else {
        return String::new();
    };
    day_name_at(date, Local::now().date_naive())
}

fn day_name_at(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        return "Heute".into();
    }
    if today.pred_opt() == Some(date) {
        return "Gestern".into();
    }
    const WEEKDAYS: [&str; 7] = [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ];
    const MONTHS: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    let weekday = WEEKDAYS[date.weekday().num_days_from_monday() as usize];
    let month = MONTHS[date.month0() as usize];
    if date.year() == today.year() {
        format!("{weekday}, {}. {month}", date.day())
    } else {
        format!("{weekday}, {}. {month} {}", date.day(), date.year())
    }
}

/// Nur die Uhrzeit — das Datum steht in der Tageszeile darüber.
pub(crate) fn time_of_day(milliseconds: i64) -> String {
    Local
        .timestamp_millis_opt(milliseconds)
        .single()
        .map(|time| time.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Die Linie hinter einem Glied: von oben bis zur Mitte des Kreises
/// (`middle`, von oben gemessen) und von dort bis unten. Am ersten Glied
/// fehlt das obere Stück, am letzten das untere. Sie liegt unter dem Inhalt;
/// der Kreis deckt sie zu und wird so zum Punkt auf der Linie.
pub(crate) fn rail(item: Div, middle: f32, top: bool, bottom: bool, color: impl Into<Hsla>) -> Div {
    let color = color.into();
    let piece = || {
        div()
            .absolute()
            .left(px(LINE_X - LINE_WIDTH / 2.0))
            .w(px(LINE_WIDTH))
            .bg(color)
    };
    // Die Kinder des Glieds kommen nach der Linie und malen über sie.
    div()
        .relative()
        .when(top, |frame| frame.child(piece().top_0().h(px(middle))))
        .when(bottom, |frame| {
            frame.child(piece().top(px(middle)).bottom_0())
        })
        .child(item)
}

/// Die Zeile eines neuen Tages: ein Punkt auf der Linie, daneben das Datum
/// in der Spalte, in der die Namen stehen.
pub(crate) fn day_row(milliseconds: i64, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .h(px(DAY_ROW))
        .items_center()
        .child(
            div()
                .w(px(LINE_X + 12.0 + crate::AVATAR / 2.0))
                .flex_shrink_0()
                .flex()
                .child(
                    div()
                        .ml(px(LINE_X - 4.0))
                        .size(px(8.0))
                        .rounded_full()
                        .border_2()
                        .border_color(theme.muted_foreground.opacity(0.6))
                        .bg(theme.background),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(day_name(milliseconds)),
        )
}

/// Wo die Linie an einer Tageszeile ihren Punkt hat.
pub(crate) const DAY_ROW_MIDDLE: f32 = DAY_ROW / 2.0;

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;
    use mail_core::Address;

    /// `hour` Uhr UTC am `day` im Dezember. Um die Mittagszeit, damit
    /// jede Zeitzone denselben Tag sieht.
    fn on(day: u32, hour: u32) -> i64 {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .and_then(|date| date.and_hms_opt(hour, 0, 0))
            .expect("Zeitpunkt")
            .and_utc()
            .timestamp_millis()
    }

    fn message(id: &str, sent_at: i64, unread: bool) -> MessageInfo {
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
            sent_at,
            unread,
            body: mail_core::Body::Text {
                content: String::new(),
            },
            attachments: Vec::new(),
            from_me: false,
            reply_to_id: None,
            quote_fold: None,
        }
    }

    fn amount(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn a_new_day_gets_a_row_the_same_day_does_not() {
        let thread_with = [
            message("1", on(20, 12), false),
            message("2", on(20, 13), false),
            message("3", on(21, 12), false),
        ];
        assert_eq!(
            items(&thread_with, None, TimeOrder::OldestFirst),
            [
                Item::Day(on(20, 12)),
                Item::Card(0),
                Item::Card(1),
                Item::Day(on(21, 12)),
                Item::Card(2),
            ]
        );
    }

    /// Das Bündel verschluckt auch die Tage darin. Danach steht immer der
    /// Tag der nächsten sichtbaren Nachricht (#11775) — vorher nur, wenn er
    /// sich von dem der letzten gebündelten unterschied, und dann stand die
    /// Nachricht unter dem Datum eines anderen Tages.
    #[test]
    fn after_the_bundle_the_next_card_always_gets_its_day() {
        let thread_with = [
            message("1", on(18, 12), false),
            message("2", on(19, 12), false),
            message("3", on(20, 12), false),
            message("4", on(20, 13), false),
            message("5", on(21, 12), false),
        ];
        assert_eq!(
            items(&thread_with, Some(1..3), TimeOrder::OldestFirst),
            [
                Item::Day(on(18, 12)),
                Item::Card(0),
                Item::Bundle(1..3),
                Item::Day(on(20, 13)),
                Item::Card(3),
                Item::Day(on(21, 12)),
                Item::Card(4),
            ]
        );
    }

    /// Even when everything happened on one day, the day line comes again
    /// after the bundle, in both directions: the card below the bundle
    /// would otherwise seem to continue what stood above it.
    #[test]
    fn after_the_bundle_the_day_comes_again_in_both_orders() {
        let thread_with: Vec<_> = (0u32..6)
            .map(|position| message(&position.to_string(), on(20, 8 + position), false))
            .collect();
        assert_eq!(
            items(&thread_with, Some(1..4), TimeOrder::OldestFirst),
            [
                Item::Day(on(20, 8)),
                Item::Card(0),
                Item::Bundle(1..4),
                Item::Day(on(20, 12)),
                Item::Card(4),
                Item::Card(5),
            ]
        );
        assert_eq!(
            items(&thread_with, Some(1..4), TimeOrder::NewestFirst),
            [
                Item::Day(on(20, 13)),
                Item::Card(5),
                Item::Card(4),
                Item::Bundle(1..4),
                Item::Day(on(20, 8)),
                Item::Card(0),
            ]
        );
    }

    /// Die Reihenfolge bleibt die des Kerns: älteste oben, neueste unten.
    #[test]
    fn the_cards_stand_in_the_order_of_the_core() {
        let thread_with: Vec<_> = (0u32..6)
            .map(|position| message(&position.to_string(), on(15 + position, 12), false))
            .collect();
        let cards: Vec<usize> = items(&thread_with, None, TimeOrder::OldestFirst)
            .into_iter()
            .filter_map(|item| match item {
                Item::Card(position) => Some(position),
                _ => None,
            })
            .collect();
        assert_eq!(cards, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn open_are_the_newest_and_the_unread() {
        let thread_with = [
            message("1", on(20, 12), false),
            message("2", on(20, 13), true),
            message("3", on(20, 14), false),
            message("4", on(20, 15), false),
        ];
        assert_eq!(
            open_on_opening(&thread_with, &HashSet::new()),
            amount(&["2", "4"])
        );
    }

    /// Was jemand aufgeklappt hat, bleibt offen; was es nicht mehr gibt,
    /// fällt heraus.
    #[test]
    fn expanded_stays_vanished_drops_out() {
        let thread_with = [
            message("1", on(20, 12), false),
            message("2", on(20, 13), false),
        ];
        assert_eq!(
            open_on_opening(&thread_with, &amount(&["1", "weg"])),
            amount(&["1", "2"])
        );
        assert!(open_on_opening(&[], &amount(&["weg"])).is_empty());
    }

    #[test]
    fn scrolls_to_the_first_unread_with_its_day() {
        let thread_with = [
            message("1", on(19, 12), false),
            message("2", on(20, 12), true),
            message("3", on(20, 13), true),
        ];
        let items = items(&thread_with, None, TimeOrder::OldestFirst);
        // Tag 19 · 1 · Tag 20 · 2 · 3
        assert_eq!(scroll_target_for(&thread_with, &items), Some(2));
    }

    #[test]
    fn without_unread_scrolls_to_the_newest() {
        let thread_with = [
            message("1", on(20, 12), false),
            message("2", on(20, 13), false),
            message("3", on(20, 14), false),
        ];
        let items = items(&thread_with, None, TimeOrder::OldestFirst);
        // Am selben Tag steht kein Tag direkt darüber: die Karte selbst.
        assert_eq!(scroll_target_for(&thread_with, &items), Some(3));
        assert_eq!(scroll_target_for(&[], &[]), None);
    }

    /// Newest first: the cards run backwards, and each day line stands
    /// above its day — above that day's newest message.
    #[test]
    fn newest_first_reverses_cards_and_keeps_day_lines_above_their_day() {
        let thread_with = [
            message("1", on(20, 12), false),
            message("2", on(20, 13), false),
            message("3", on(21, 12), false),
            message("4", on(22, 12), false),
            message("5", on(22, 13), false),
        ];
        assert_eq!(
            items(&thread_with, None, TimeOrder::NewestFirst),
            [
                Item::Day(on(22, 13)),
                Item::Card(4),
                Item::Card(3),
                Item::Day(on(21, 12)),
                Item::Card(2),
                Item::Day(on(20, 13)),
                Item::Card(1),
                Item::Card(0),
            ]
        );
    }

    /// Both directions show the same messages and the same days, only
    /// mirrored: the cards in exactly reverse order, one day line per day.
    #[test]
    fn both_orders_show_the_same_cards_and_days_mirrored() {
        let thread_with: Vec<_> = [(18, 9), (18, 15), (19, 10), (20, 8), (20, 11), (20, 17)]
            .iter()
            .enumerate()
            .map(|(position, (day, hour))| message(&position.to_string(), on(*day, *hour), false))
            .collect();
        let cards = |order| -> Vec<usize> {
            items(&thread_with, None, order)
                .into_iter()
                .filter_map(|item| match item {
                    Item::Card(position) => Some(position),
                    _ => None,
                })
                .collect()
        };
        let mut reversed = cards(TimeOrder::OldestFirst);
        reversed.reverse();
        assert_eq!(cards(TimeOrder::NewestFirst), reversed);
        let days = |order| {
            items(&thread_with, None, order)
                .into_iter()
                .filter(|item| matches!(item, Item::Day(_)))
                .count()
        };
        assert_eq!(days(TimeOrder::OldestFirst), 3);
        assert_eq!(days(TimeOrder::NewestFirst), 3);
    }

    /// Newest first, the bundle of older messages stands below the newer
    /// ones — at the place of its newest message — and still swallows the
    /// days inside it.
    #[test]
    fn newest_first_puts_the_bundle_below() {
        let thread_with = [
            message("1", on(18, 12), false),
            message("2", on(19, 12), false),
            message("3", on(20, 12), false),
            message("4", on(20, 13), false),
            message("5", on(21, 12), false),
        ];
        assert_eq!(
            items(&thread_with, Some(1..3), TimeOrder::NewestFirst),
            [
                Item::Day(on(21, 12)),
                Item::Card(4),
                Item::Day(on(20, 13)),
                Item::Card(3),
                Item::Bundle(1..3),
                Item::Day(on(18, 12)),
                Item::Card(0),
            ]
        );
    }

    /// Newest first, the view rolls to the topmost unread message (the
    /// newest unread one), together with its day line.
    #[test]
    fn newest_first_rolls_to_the_topmost_unread_with_its_day() {
        let thread_with = [
            message("1", on(19, 12), false),
            message("2", on(20, 12), true),
            message("3", on(20, 13), true),
            message("4", on(21, 12), false),
        ];
        let items = items(&thread_with, None, TimeOrder::NewestFirst);
        // Tag 21 · 4 · Tag 20 · 3 · 2 · Tag 19 · 1
        assert_eq!(scroll_target_for(&thread_with, &items), Some(2));
    }

    /// Without unread messages the newest is the target — newest first,
    /// that is the very top, day line included.
    #[test]
    fn newest_first_without_unread_rolls_to_the_top() {
        let thread_with = [
            message("1", on(19, 12), false),
            message("2", on(20, 12), false),
        ];
        let items = items(&thread_with, None, TimeOrder::NewestFirst);
        assert_eq!(scroll_target_for(&thread_with, &items), Some(0));
    }

    #[test]
    fn time_order_survives_saving_and_reading() {
        let dir = std::env::temp_dir().join(format!("rustymail-time-order-{}", std::process::id()));
        let target = TimeOrder::file(dir.join("deep").to_str().expect("path"));
        assert_eq!(TimeOrder::read_from(&target), TimeOrder::OldestFirst);
        for order in [TimeOrder::NewestFirst, TimeOrder::OldestFirst] {
            order.save_to(&target).expect("save");
            assert_eq!(TimeOrder::read_from(&target), order);
        }
        assert!(!target.with_extension("new").exists());
        std::fs::write(&target, "sideways\n").expect("write");
        assert_eq!(TimeOrder::read_from(&target), TimeOrder::OldestFirst);
        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn days_are_named_as_people_say_them() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).expect("Datum");
        let day = |j, m, t| NaiveDate::from_ymd_opt(j, m, t).expect("Datum");
        assert_eq!(day_name_at(day(2026, 12, 22), today), "Heute");
        assert_eq!(day_name_at(day(2026, 12, 21), today), "Gestern");
        assert_eq!(
            day_name_at(day(2026, 12, 20), today),
            "Sonntag, 20. Dezember"
        );
        assert_eq!(day_name_at(day(2026, 3, 2), today), "Montag, 2. März");
        assert_eq!(
            day_name_at(day(2025, 12, 31), today),
            "Mittwoch, 31. Dezember 2025"
        );
    }
}
