package de.rustymail.app.ui

import android.app.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import de.rustymail.app.R
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZonedDateTime
import java.time.temporal.TemporalAdjusters

/** Eine Weckzeit zur Auswahl: „Morgen früh · morgen 08:00". */
data class Vorschlag(
    val name: String,
    val wann: String,
    val bis: Long,
)

/**
 * Dieselben festen Zeiten wie auf dem Desktop:
 * - **Heute Abend** 18:00 — nur bis 17:00, sonst lohnt es nicht.
 * - **Morgen früh** 08:00.
 * - **Nächste Woche** Montag 08:00 (auch an einem Montag: der nächste).
 * Sonntags ist „nächste Woche" morgen früh — dann steht es nur einmal da.
 */
fun vorschlaege(
    texts: Texts,
    jetzt: ZonedDateTime,
): List<Vorschlag> {
    val heute = jetzt.toLocalDate()
    val liste = mutableListOf<Vorschlag>()

    fun dazu(
        name: Int,
        tag: LocalDate,
        stunde: Int,
    ) {
        val bis = tag.atTime(LocalTime.of(stunde, 0)).atZone(jetzt.zone)
        val ms = bis.toInstant().toEpochMilli()
        if (bis.isAfter(jetzt) && liste.none { it.bis == ms }) {
            liste += Vorschlag(texts.get(name), wannLesbar(texts, bis, jetzt), ms)
        }
    }
    if (jetzt.hour < ABEND_BIS) dazu(R.string.this_evening, heute, ABEND)
    dazu(R.string.tomorrow_morning, heute.plusDays(1), FRUEH)
    val montag = heute.with(TemporalAdjusters.next(DayOfWeek.MONDAY))
    dazu(R.string.next_week, montag, FRUEH)
    return liste
}

/** „18:00", „morgen 08:00" oder „Mo 21.12. 08:00". */
internal fun wannLesbar(
    texts: Texts,
    bis: ZonedDateTime,
    jetzt: ZonedDateTime,
): String {
    val uhr = bis.format(texts.dateFormat(R.string.time_pattern))
    return when (bis.toLocalDate()) {
        jetzt.toLocalDate() -> {
            uhr
        }

        jetzt.toLocalDate().plusDays(1) -> {
            texts.get(R.string.tomorrow_at, uhr)
        }

        // Der Wochentag in zwei Buchstaben ohne Punkt, wie auf dem Desktop („Mo 21.12.").
        else -> {
            val tag = texts.get(WOCHENTAGE[bis.dayOfWeek.value - 1])
            "$tag ${bis.format(texts.dateFormat(R.string.weekday_day_time_pattern))}"
        }
    }
}

/** Ein frei gewählter Tag: 08:00 an diesem Tag, wie auf dem Desktop. */
fun amTagFrueh(
    tag: LocalDate,
    jetzt: ZonedDateTime,
): Long =
    tag
        .atTime(LocalTime.of(FRUEH, 0))
        .atZone(jetzt.zone)
        .toInstant()
        .toEpochMilli()

/**
 * Das Schlummern-Menü. Die Zeiten werden beim Öffnen gerechnet, nicht beim
 * ersten Zeichnen — ein Bildschirm steht auch über Nacht.
 */
@Composable
fun SchlummerMenue(
    offen: Boolean,
    schliessen: () -> Unit,
    waehlen: (bis: Long) -> Unit,
) {
    val kontext = LocalContext.current
    val texts = texts()
    val vorschlaege = remember(offen, texts) { if (offen) vorschlaege(texts, ZonedDateTime.now()) else emptyList() }
    DropdownMenu(expanded = offen, onDismissRequest = schliessen) {
        vorschlaege.forEach { vorschlag ->
            DropdownMenuItem(
                text = { Text("${vorschlag.name}  ·  ${vorschlag.wann}") },
                onClick = {
                    schliessen()
                    waehlen(vorschlag.bis)
                },
            )
        }
        HorizontalDivider()
        DropdownMenuItem(
            text = { Text(stringResource(R.string.pick_date)) },
            leadingIcon = { Icon(Symbole.Wecker, contentDescription = null) },
            onClick = {
                schliessen()
                val jetzt = ZonedDateTime.now()
                val morgen = jetzt.toLocalDate().plusDays(1)
                DatePickerDialog(
                    kontext,
                    { _, jahr, monat, tag -> waehlen(amTagFrueh(LocalDate.of(jahr, monat + 1, tag), jetzt)) },
                    morgen.year,
                    morgen.monthValue - 1,
                    morgen.dayOfMonth,
                ).apply { datePicker.minDate = jetzt.toInstant().toEpochMilli() }
                    .show()
            },
        )
    }
}

private val WOCHENTAGE =
    listOf(
        R.string.weekday_short_monday,
        R.string.weekday_short_tuesday,
        R.string.weekday_short_wednesday,
        R.string.weekday_short_thursday,
        R.string.weekday_short_friday,
        R.string.weekday_short_saturday,
        R.string.weekday_short_sunday,
    )
private const val ABEND = 18
private const val ABEND_BIS = 17
private const val FRUEH = 8
