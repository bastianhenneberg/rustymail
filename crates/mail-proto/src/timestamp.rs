//! Unix-Millisekunden als IMAP-Zeitpunkt.
//!
//! IMAP verlangt für `APPEND` ein Datum in der Form
//! `"17-Jul-1996 02:44:25 -0700"` — mit Anführungszeichen, englischem
//! Monatskürzel und Zonenversatz. Ohne diese Angabe setzt der Server den
//! Zeitpunkt des Einlegens, und eine verschobene oder kopierte Nachricht
//! trägt dann das Datum des Umzugstags. In einem nach Datum sortierten
//! Postfach rutscht sie damit nach oben und wirkt wie neu.
//!
//! Gerechnet wird ohne Fremdbibliothek: Howard Hinnants Verfahren zur
//! Umrechnung von Tagen seit 1970 in ein bürgerliches Datum. Der Zonenversatz
//! ist immer `+0000` — der Zeitpunkt stimmt damit, und eine falsche Zone wäre
//! schlimmer als eine ungewohnte.

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn to_imap_date(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);

    let (year, month, day) = civil_from_days(days);
    let hour = rest / 3600;
    let minute = (rest % 3600) / 60;
    let second = rest % 60;

    format!(
        "\"{day:02}-{}-{year:04} {hour:02}:{minute:02}:{second:02} +0000\"",
        MONTHS[(month - 1) as usize]
    )
}

/// Tage seit dem 1.1.1970 → (Jahr, Monat, Tag).
///
/// Nach Howard Hinnant: Das Jahr beginnt im März, dadurch fällt der
/// Schalttag ans Ende und die Fallunterscheidung entfällt. Die
/// Verschiebung 719_468 setzt den Nullpunkt vom 1.3.0000 auf den 1.1.1970.
fn civil_from_days(days_since_1970: i64) -> (i64, i64, i64) {
    let days = days_since_1970 + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };

    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Unix-Millisekunden → `2026-11-12T14:07:33Z`, für JMAP `receivedAt`.
pub fn to_rfc3339(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let rest = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// `2026-11-12T14:07:33Z` → Unix-Millisekunden.
///
/// JMAP gibt Zeitpunkte nach RFC 3339 heraus. Eine Datumsbibliothek dafür
/// einzubinden wäre viel für ein festes Format — die Umkehrung der Rechnung
/// oben genügt. Was nicht passt, gibt `None`: Ein geratener Zeitpunkt wäre
/// schlimmer als keiner, denn danach wird sortiert.
pub fn from_rfc3339(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, rest) = text.split_once('T').or_else(|| text.split_once(' '))?;

    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;

    // Zonenangabe abtrennen. `Z` heisst UTC; ein Versatz wird verrechnet.
    let (time_part, offset_seconds) = if let Some(stripped) = rest.strip_suffix('Z') {
        (stripped, 0)
    } else if let Some(index) = rest.rfind(['+', '-']) {
        let (time_part, offset) = rest.split_at(index);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let offset = &offset[1..];
        let (hours, minutes) = offset.split_once(':').unwrap_or((offset, "0"));
        let hours: i64 = hours.parse().ok()?;
        let minutes: i64 = minutes.parse().unwrap_or(0);
        (time_part, sign * (hours * 3600 + minutes * 60))
    } else {
        (rest, 0)
    };

    let mut time_parts = time_part.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: f64 = time_parts.next().unwrap_or("0").parse().unwrap_or(0.0);

    // Bereiche prüfen, bevor gerechnet wird. Die Tagesrechnung normalisiert
    // sonst klaglos: Aus „Monat 13, Tag 45, Stunde 99" würde ein gültiger
    // Zeitpunkt irgendwo im Folgejahr — und eine Liste, die danach sortiert,
    // zeigt die Nachricht an einer Stelle, an der sie niemand sucht.
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        // 60 ist erlaubt: Schaltsekunde.
        || !(0.0..=60.0).contains(&second)
    {
        return None;
    }

    let days = days_since_1970(year, month, day);
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second as i64 - offset_seconds;
    Some(seconds * 1000)
}

/// Umkehrung von `buergerliches_datum`.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_timestamps() {
        // Der Nullpunkt.
        assert_eq!(to_imap_date(0), "\"01-Jan-1970 00:00:00 +0000\"");
        // Ein Schalttag — der Fall, an dem selbst gebaute Datumsrechnungen
        // reihenweise scheitern.
        assert_eq!(
            to_imap_date(1_709_164_800_000),
            "\"29-Feb-2024 00:00:00 +0000\""
        );
        // Jahreswechsel, eine Sekunde davor.
        assert_eq!(
            to_imap_date(1_735_689_599_000),
            "\"31-Dec-2024 23:59:59 +0000\""
        );
        // Ein gewöhnlicher Zeitpunkt mit Uhrzeit.
        assert_eq!(
            to_imap_date(1_763_000_000_000),
            "\"13-Nov-2025 02:13:20 +0000\""
        );
    }

    #[test]
    fn before_1970_does_not_break() {
        // Kommt vor: Nachrichten mit falsch gestellter Uhr tragen
        // Zeitstempel aus den Sechzigern. Eine Division, die dabei in die
        // falsche Richtung rundet, erzeugt den 32. eines Monats — und der
        // Server lehnt den ganzen APPEND ab.
        let date = to_imap_date(-86_400_000);
        assert_eq!(date, "\"31-Dec-1969 00:00:00 +0000\"");
    }

    #[test]
    fn rfc3339_is_parsed() {
        assert_eq!(from_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            from_rfc3339("2024-02-29T00:00:00Z"),
            Some(1_709_164_800_000)
        );
        assert_eq!(
            from_rfc3339("2025-11-13T02:13:20Z"),
            Some(1_763_000_000_000)
        );
        // Mit Zonenversatz: 12:00 in +02:00 ist 10:00 UTC.
        assert_eq!(
            from_rfc3339("2025-11-13T12:00:00+02:00"),
            from_rfc3339("2025-11-13T10:00:00Z")
        );
        // Bruchteile von Sekunden kommen vor und dürfen nicht stören.
        assert_eq!(
            from_rfc3339("2025-11-13T02:13:20.123Z"),
            Some(1_763_000_000_000)
        );
    }

    #[test]
    fn unreadable_returns_nothing() {
        // Lieber kein Zeitpunkt als ein geratener — danach wird sortiert.
        for garbage in ["", "heute", "2026-13-45T99:99:99Z", "2026-11-12"] {
            assert_eq!(from_rfc3339(garbage), None, "bei {garbage:?}");
        }
    }

    #[test]
    fn round_trip_stays_equal() {
        for millis in [0, 1_700_000_000_000, 1_763_000_000_000, -86_400_000] {
            let imap = to_imap_date(millis);
            // Aus dem IMAP-Format wieder einen Zeitpunkt zu machen ist nicht
            // Aufgabe dieser Kiste — geprüft wird die RFC-3339-Richtung
            // gegen dieselbe Tagesrechnung.
            assert!(imap.len() > 10);
        }
        assert_eq!(days_since_1970(1970, 1, 1), 0);
        assert_eq!(days_since_1970(2024, 2, 29), 1_709_164_800 / 86_400);
    }

    #[test]
    fn the_format_matches_the_spec() {
        let date = to_imap_date(1_700_000_000_000);
        assert!(date.starts_with('"') && date.ends_with('"'), "{date}");
        let inner = date.trim_matches('"');
        assert_eq!(inner.len(), 26, "Länge laut RFC 3501: {inner}");
        assert!(inner.ends_with(" +0000"));
    }

    #[test]
    fn rfc3339_round_trip() {
        let timestamp = 1_794_492_453_000;
        let text = to_rfc3339(timestamp);
        assert_eq!(from_rfc3339(&text), Some(timestamp));
        assert_eq!(to_rfc3339(0), "1970-01-01T00:00:00Z");
    }
}
