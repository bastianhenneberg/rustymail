package de.rustymail.app.lesen

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.clockTime
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.kern.Adresse
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht

/**
 * Eine offene Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie
 * auf dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht"
 * zeigt stattdessen das flache Dokument des Kerns. Beide zeigen die gefaltete
 * Fassung, und die [Faltleiste] sagt, was fehlt.
 */
@Composable
internal fun Nachricht(
    eintrag: Eintrag.Offen,
    zustand: GespraechZustand,
    tools: MessageTools,
    place: RailPlace,
) {
    val (umklappen, bilder, verweis) = tools
    val nachricht = eintrag.nachricht
    var schlicht by rememberSaveable { mutableStateOf(false) }
    val koerper = sichtbar(nachricht, zustand)
    val html = (koerper as? Koerper.Html)?.html?.takeIf { it.isNotBlank() }
    // Eine einzelne Nachricht zuzuklappen liesse nichts zu lesen übrig.
    val zuklappen = { umklappen { it.nachrichtUmklappen(nachricht.id) } }.takeIf { zustand.nachrichten.size > 1 }
    Column(Modifier.fillMaxWidth().background(ownBackground(nachricht))) {
        Nachrichtenkopf(eintrag, zuklappen, place) {
            if (html != null) {
                TextButton(onClick = { schlicht = !schlicht }) {
                    Text(if (schlicht) "Originalansicht" else "Schlichte Ansicht")
                }
            }
        }
        // Über der Mail: Auf dem Grund der App statt auf dem fremden der Mail,
        // und bei langem Verlauf bleibt „Verlauf ausblenden“ in Reichweite.
        Faltleiste(nachricht, zustand.stapel, umklappen)
        if (html == null || schlicht) {
            Box(Modifier.padding(horizontal = 16.dp).padding(top = 8.dp, bottom = 16.dp)) {
                Koerperansicht(koerper, verweis)
            }
        } else {
            Originalblatt(
                html,
                nachricht.id,
                bilder,
                versagt = { schlicht = true },
                verweis = verweis,
            )
        }
    }
}

/** Absender, Empfänger, Datum mit [umschalter] daneben, Anhänge. Antippen klappt zu. */
@Composable
private fun Nachrichtenkopf(
    eintrag: Eintrag.Offen,
    zuklappen: (() -> Unit)?,
    place: RailPlace,
    umschalter: @Composable () -> Unit,
) {
    val nachricht = eintrag.nachricht
    val antippbar =
        zuklappen?.let { Modifier.clickable(onClickLabel = "Zuklappen", onClick = it) } ?: Modifier
    // The body below covers the line: it runs through the header only.
    Row(
        antippbar
            .fillMaxWidth()
            .rail(railColor(), place.first, place.last, CARD_MIDDLE)
            .padding(start = 16.dp, end = 4.dp, top = CARD_TOP, bottom = 8.dp),
    ) {
        Verlaufskreis(nachricht, place.avatar)
        Column(Modifier.padding(start = CONTENT_START - 16.dp - AVATAR).weight(1f)) {
            Kopfzeilen(eintrag, umschalter)
        }
    }
}

@Composable
private fun Kopfzeilen(
    eintrag: Eintrag.Offen,
    umschalter: @Composable () -> Unit,
) {
    val nachricht = eintrag.nachricht
    val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        Absender(nachricht, Modifier.padding(end = 12.dp)) {
            Text(
                name(nachricht.von),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        eintrag.bezug?.let { Bezug(it) }
        val an = (nachricht.an + nachricht.kopie).joinToString(", ") { name(it) }
        if (an.isNotEmpty()) {
            Text(
                "an $an",
                style = MaterialTheme.typography.bodySmall,
                color = gedaempft,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                clockTime(nachricht.gesendetAm),
                style = MaterialTheme.typography.bodySmall,
                color = gedaempft,
                modifier = Modifier.weight(1f),
            )
            umschalter()
        }
        nachricht.anhaenge.forEach { anhang ->
            Text(
                "📎 ${anhang.dateiname} (${groesse(anhang.groesse)})",
                style = MaterialTheme.typography.bodyMedium,
                color = gedaempft,
            )
        }
    }
}

/** Eine bekannte Nachricht als Zeile: Absender, Zeit, Anfang des Textes. Antippen klappt auf. */
@Composable
internal fun Zugeklappt(
    nachricht: NachrichtAnsicht,
    bezug: String?,
    place: RailPlace,
    aufklappen: () -> Unit,
) {
    val gewicht = if (nachricht.ungelesen) FontWeight.Bold else FontWeight.Normal
    val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier
            .fillMaxWidth()
            .background(ownBackground(nachricht))
            .clickable(onClickLabel = "Aufklappen", onClick = aufklappen)
            .rail(railColor(), place.first, place.last, CARD_MIDDLE)
            .padding(start = 16.dp, end = 16.dp, top = CARD_TOP, bottom = 12.dp),
    ) {
        Verlaufskreis(nachricht, place.avatar)
        Column(Modifier.padding(start = CONTENT_START - 16.dp - AVATAR).weight(1f)) {
            ZugeklapptText(nachricht, bezug, gewicht, gedaempft)
        }
    }
}

@Composable
private fun ZugeklapptText(
    nachricht: NachrichtAnsicht,
    bezug: String?,
    gewicht: FontWeight,
    gedaempft: Color,
) {
    Column {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (nachricht.ungelesen) Box(Modifier.size(8.dp).background(zusatzfarben.ungelesen, CircleShape))
            Absender(nachricht, Modifier.weight(1f)) {
                Text(name(nachricht.von), fontWeight = gewicht, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text(
                clockTime(nachricht.gesendetAm),
                style = MaterialTheme.typography.labelMedium,
                color = gedaempft,
            )
        }
        bezug?.let { Bezug(it) }
        Text(
            vorschau(nachricht.koerper),
            style = MaterialTheme.typography.bodySmall,
            fontWeight = gewicht,
            color = gedaempft,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** „3 weitere Nachrichten“: ältere gelesene. Antippen löst das Bündel für dieses Gespräch auf. */
@Composable
internal fun Buendelzeile(
    anzahl: Int,
    place: RailPlace,
    oeffnen: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = "Alle zeigen", onClick = oeffnen)
            .heightIn(min = BUNDLE_ROW)
            .rail(railColor(), place.first, place.last, BUNDLE_ROW / 2)
            .padding(start = CONTENT_START, end = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, tint = gedaempft)
        Text("$anzahl weitere Nachrichten", style = MaterialTheme.typography.labelLarge, color = gedaempft)
    }
}

/** Der Name, bei eigenen Nachrichten mit „Du“ dahinter. Ein langer Name weicht der Marke. */
@Composable
private fun Absender(
    nachricht: NachrichtAnsicht,
    modifier: Modifier,
    name: @Composable () -> Unit,
) {
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f, fill = false)) { name() }
        if (nachricht.vonMir) DuMarke()
    }
}

/** In der Farbe, die in dieser App „eigen oder gewählt“ heisst. */
@Composable
private fun DuMarke() {
    val farbe = MaterialTheme.colorScheme.primary
    Surface(
        color = farbe.copy(alpha = MARKENGRUND),
        contentColor = farbe,
        shape = MaterialTheme.shapes.extraSmall,
        border = BorderStroke(1.dp, farbe.copy(alpha = MARKENRAND)),
    ) {
        Text("Du", style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 5.dp))
    }
}

/** „↳ auf Jana Albrecht“: wo ein Seitenstrang ansetzt. */
@Composable
private fun Bezug(text: String) {
    Text(
        "↳ $text",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

internal fun name(adresse: Adresse): String = adresse.name?.takeIf { it.isNotBlank() } ?: adresse.adresse

/** „12 KB", „3,4 MB" — für die Anhangsliste. */
internal fun groesse(bytes: ULong): String {
    val kb = bytes.toDouble() / KIBI
    return when {
        kb < 1 -> "$bytes B"
        kb < KIBI -> "${kb.toInt()} KB"
        else -> "%.1f MB".format(java.util.Locale.GERMANY, kb / KIBI)
    }
}

private const val KIBI = 1024.0

/** So kräftig wie am Desktop. */
private const val MARKENGRUND = 0.12f
private const val MARKENRAND = 0.4f
