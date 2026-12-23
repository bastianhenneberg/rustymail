package de.rustymail.app.ui

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

private val DEUTSCH = Locale.GERMANY
private val UHRZEIT = DateTimeFormatter.ofPattern("HH:mm", DEUTSCH)
private val TAG_MONAT = DateTimeFormatter.ofPattern("d. MMM", DEUTSCH)
private val DATUM = DateTimeFormatter.ofPattern("dd.MM.yy", DEUTSCH)
private val LANG = DateTimeFormatter.ofPattern("d. MMMM yyyy, HH:mm", DEUTSCH)
private val ZITAT = DateTimeFormatter.ofPattern("dd.MM.yyyy 'um' HH:mm", DEUTSCH)

/** In der Liste: heute die Uhrzeit, dieses Jahr Tag und Monat, sonst das Datum. */
fun kurzeZeit(
    ms: Long,
    jetztMs: Long = System.currentTimeMillis(),
    zone: ZoneId = ZoneId.systemDefault(),
): String {
    val dann = Instant.ofEpochMilli(ms).atZone(zone)
    val jetzt = Instant.ofEpochMilli(jetztMs).atZone(zone)
    return when {
        dann.toLocalDate() == jetzt.toLocalDate() -> UHRZEIT.format(dann)
        dann.year == jetzt.year -> TAG_MONAT.format(dann)
        else -> DATUM.format(dann)
    }
}

/** Über einer Nachricht: „15. Dezember 2026, 14:03". */
fun langeZeit(
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = LANG.format(Instant.ofEpochMilli(ms).atZone(zone))

/** In der Zeile über einem Zitat: „15.12.2026 um 14:03", wie auf dem Desktop. */
fun zitatZeit(
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = ZITAT.format(Instant.ofEpochMilli(ms).atZone(zone))

/** In the conversation, under a day row: only the time, „14:03“. */
fun clockTime(
    ms: Long,
    zone: ZoneId = ZoneId.systemDefault(),
): String = UHRZEIT.format(Instant.ofEpochMilli(ms).atZone(zone))
