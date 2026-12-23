package de.rustymail.app.ui

import de.rustymail.app.R
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/**
 * A date pattern from the texts, in the app's language: German „1. Dez.“,
 * English „1 Dec“. The patterns stand in `android.toml`, because Java's
 * pattern language is not chrono's or ICU's.
 */
fun Texts.dateFormat(pattern: Int): DateTimeFormatter = DateTimeFormatter.ofPattern(get(pattern), locale)

/** In der Liste: heute die Uhrzeit, dieses Jahr Tag und Monat, sonst das Datum. */
fun kurzeZeit(
    texts: Texts,
    ms: Long,
    jetztMs: Long = System.currentTimeMillis(),
    zone: ZoneId = ZoneId.systemDefault(),
): String {
    val dann = Instant.ofEpochMilli(ms).atZone(zone)
    val jetzt = Instant.ofEpochMilli(jetztMs).atZone(zone)
    val muster =
        when {
            dann.toLocalDate() == jetzt.toLocalDate() -> R.string.time_pattern
            dann.year == jetzt.year -> R.string.day_month_pattern
            else -> R.string.short_date_pattern
        }
    return texts.dateFormat(muster).format(dann)
}

/** Über einer Nachricht: „15. Dezember 2026, 14:03". */
fun langeZeit(
    texts: Texts,
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = texts.dateFormat(R.string.long_date_time_pattern).format(Instant.ofEpochMilli(ms).atZone(zone))

/**
 * In der Zeile über einem Zitat: „15.12.2026 um 14:03", wie auf dem Desktop.
 * Sie geht in die Mail, in der Sprache der App.
 */
fun zitatZeit(
    texts: Texts,
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = texts.dateFormat(R.string.quote_date_pattern).format(Instant.ofEpochMilli(ms).atZone(zone))

/** In the conversation, under a day row: only the time, „14:03“. */
fun clockTime(
    texts: Texts,
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = texts.dateFormat(R.string.time_pattern).format(Instant.ofEpochMilli(ms).atZone(zone))
