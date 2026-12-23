package de.rustymail.app.lesen

import de.rustymail.app.XmlTexts
import de.rustymail.app.nachricht
import de.rustymail.core.Body
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate
import java.time.ZoneOffset

class TimelineTest {
    private val utc = ZoneOffset.UTC

    /** Read, sent on [day] (December 2026) at [hour] UTC. */
    private fun at(
        id: String,
        day: Int,
        hour: Int = 9,
        unread: Boolean = false,
    ) = nachricht(id, Body.Text("Text $id")).copy(
        unread = unread,
        sentAt =
            LocalDate
                .of(2026, 12, day)
                .atTime(hour, 0)
                .toInstant(utc)
                .toEpochMilli(),
    )

    private fun rows(entries: List<Eintrag>) =
        entries.map {
            when (it) {
                is Eintrag.Day -> "${it.date.dayOfMonth}."
                is Eintrag.Buendel -> "+${it.anzahl}"
                else -> it.kennung
            }
        }

    @Test
    fun a_day_row_stands_where_the_date_changes() {
        val messages = listOf(at("1", 20), at("2", 20, 15), at("3", 21), at("4", 23))
        val entries = eintraege(messages, Stapel(setOf("1", "2", "3", "4")), utc)
        assertEquals(listOf("20.", "1", "2", "21.", "3", "23.", "4"), rows(entries))
    }

    /** After a bundle, the next message gets a row if its day is not the last one shown. */
    @Test
    fun after_a_bundle_a_day_row_appears_only_if_the_day_changes() {
        val messages = (1..8).map { at("$it", if (it < 7) 20 else 22, hour = it) }
        val entries = eintraege(messages, Stapel(setOf("8")), utc)
        assertEquals(listOf("20.", "1", "+4", "6", "22.", "7", "8"), rows(entries))

        val sameDay = (1..8).map { at("$it", 20, hour = it) }
        assertEquals(listOf("20.", "1", "+4", "6", "7", "8"), rows(eintraege(sameDay, Stapel(setOf("8")), utc)))
    }

    /** Found on the emulator: a bundle spanning two days must not hide the second day's row. */
    @Test
    fun a_bundle_across_days_does_not_swallow_the_next_day() {
        val messages =
            listOf(at("1", 20), at("2", 20, 11), at("3", 21, 8), at("4", 21, 9), at("5", 21, 17), at("6", 22))
        val entries = eintraege(messages, Stapel(setOf("6")), utc)
        assertEquals(listOf("20.", "1", "+2", "21.", "4", "5", "22.", "6"), rows(entries))
    }

    @Test
    fun the_view_opens_at_the_first_unread_with_its_day() {
        val messages = listOf(at("1", 20), at("2", 21, unread = true), at("3", 21, 12, unread = true))
        val entries = eintraege(messages, Stapel.anfangs(messages), utc)
        // 20., 1, 21., 2, 3 → the day row above „2“
        assertEquals(2, scrollTarget(entries))
    }

    /** Counter-check: nothing unread → the newest, without a day row of its own directly above. */
    @Test
    fun without_unread_the_view_opens_at_the_newest() {
        val messages = listOf(at("1", 20), at("2", 20, 10), at("3", 20, 11))
        val entries = eintraege(messages, Stapel.anfangs(messages), utc)
        assertEquals(3, scrollTarget(entries))
        assertNull(scrollTarget(emptyList()))
    }

    @Test
    fun day_names_read_like_the_desktop() {
        val today = LocalDate.of(2026, 12, 23)
        assertEquals("Heute", dayName(XmlTexts.GERMAN, today, today))
        assertEquals("Gestern", dayName(XmlTexts.GERMAN, today.minusDays(1), today))
        assertEquals("Montag, 21. Dezember", dayName(XmlTexts.GERMAN, today.minusDays(2), today))
        assertEquals("Mittwoch, 24. Dezember 2025", dayName(XmlTexts.GERMAN, LocalDate.of(2025, 12, 24), today))
    }

    @Test
    fun day_names_in_english() {
        val today = LocalDate.of(2026, 12, 23)
        assertEquals("Today", dayName(XmlTexts.ENGLISH, today, today))
        assertEquals("Yesterday", dayName(XmlTexts.ENGLISH, today.minusDays(1), today))
        assertEquals("Monday, 21 December", dayName(XmlTexts.ENGLISH, today.minusDays(2), today))
        assertEquals("Wednesday, 24 December 2025", dayName(XmlTexts.ENGLISH, LocalDate.of(2025, 12, 24), today))
    }

    /** Newest first: the days turn around, each keeps its row on top, its messages newest first. */
    @Test
    fun newest_first_turns_days_and_messages_around() {
        val messages = listOf(at("1", 20), at("2", 20, 15), at("3", 21), at("4", 23))
        val entries = eintraege(messages, Stapel(setOf("1", "2", "3", "4")), utc)
        assertEquals(listOf("23.", "4", "21.", "3", "20.", "2", "1"), rows(inOrder(entries, newestFirst = true)))
        assertEquals(rows(entries), rows(inOrder(entries, newestFirst = false)))
    }

    /** With the newest on top, the view still opens at the first unread, below its day row. */
    @Test
    fun newest_first_opens_at_the_first_unread() {
        val messages = listOf(at("1", 20), at("2", 21, unread = true), at("3", 21, 12))
        val entries = inOrder(eintraege(messages, Stapel.anfangs(messages), utc), newestFirst = true)
        // 21., 3, 2, 20., 1 → „2“ has no day row directly above it
        assertEquals(2, scrollTarget(entries))
    }
}
