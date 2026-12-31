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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.clockTime
import de.rustymail.app.ui.texts
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.Address
import de.rustymail.core.Body
import de.rustymail.core.MessageInfo

/**
 * Eine offene Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie
 * auf dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht"
 * zeigt stattdessen das flache Dokument des Kerns. Beide zeigen die gefaltete
 * Fassung. Was fehlt und was sich umstellen lässt, steht im [ViewPanel].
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
    var panelOpen by rememberSaveable { mutableStateOf(false) }
    val koerper = sichtbar(nachricht, zustand)
    val html = (koerper as? Body.Html)?.html?.takeIf { it.isNotBlank() }
    // The plain view only names images, it loads none.
    val images = remoteImages(html.takeUnless { schlicht }, nachricht.id, bilder)
    val options = ViewOptions(nachricht, zustand.stapel, images, schlicht.takeIf { html != null })
    // Eine einzelne Nachricht zuzuklappen liesse nichts zu lesen übrig.
    val zuklappen = { umklappen { it.nachrichtUmklappen(nachricht.id) } }.takeIf { zustand.nachrichten.size > 1 }
    Column(Modifier.fillMaxWidth().background(ownBackground(nachricht))) {
        val knopf: (@Composable () -> Unit)? =
            if (options.any) {
                { ViewButton(panelOpen, options.shortened) { panelOpen = !panelOpen } }
            } else {
                null
            }
        Nachrichtenkopf(eintrag, zuklappen, place, knopf)
        AttachmentsAt(AttachmentPlace.ABOVE, nachricht, tools)
        // Über der Mail: Auf dem Grund der App statt auf dem fremden der Mail,
        // und bei langem Verlauf bleibt „Verlauf ausblenden“ in Reichweite.
        if (panelOpen && options.any) {
            ViewPanel(options, ViewActions(umklappen, bilder) { schlicht = !schlicht })
        } else if (images?.allowed == false) {
            BlockedImages(images, load = { bilder.erlauben(nachricht.id) }, open = { panelOpen = true })
        }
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
        AttachmentsAt(AttachmentPlace.BELOW, nachricht, tools, Modifier.padding(top = 8.dp))
    }
}

/** Absender und Empfänger, rechts daneben der [knopf]. Antippen klappt zu, am Namen zeigt es die Adresse. */
@Composable
private fun Nachrichtenkopf(
    eintrag: Eintrag.Offen,
    zuklappen: (() -> Unit)?,
    place: RailPlace,
    knopf: (@Composable () -> Unit)?,
) {
    val nachricht = eintrag.nachricht
    val antippbar =
        zuklappen?.let { Modifier.clickable(onClickLabel = stringResource(R.string.collapse), onClick = it) }
            ?: Modifier
    // The body below covers the line: it runs through the header only.
    Row(
        antippbar
            .fillMaxWidth()
            .rail(railColor(), place.first, place.last, CARD_MIDDLE)
            // The button brings its own room around the icon.
            .padding(start = 16.dp, end = if (knopf == null) 16.dp else 4.dp, top = CARD_TOP, bottom = 8.dp),
    ) {
        Verlaufskreis(nachricht, place.avatar)
        Column(Modifier.padding(start = CONTENT_START - 16.dp - AVATAR).weight(1f)) {
            Kopfzeilen(eintrag, place.timeAbove)
        }
        knopf?.invoke()
    }
}

@Composable
private fun Kopfzeilen(
    eintrag: Eintrag.Offen,
    timeAbove: Boolean,
) {
    val nachricht = eintrag.nachricht
    val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Absender(nachricht, Modifier.weight(1f).padding(end = 12.dp)) {
                SenderAddress(nachricht.from.address) {
                    Text(
                        name(nachricht.from),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            // Only the first message of a day has its time beside the date.
            if (!timeAbove) {
                Text(
                    clockTime(texts(), nachricht.sentAt),
                    style = MaterialTheme.typography.labelMedium,
                    color = gedaempft,
                )
            }
        }
        eintrag.bezug?.let { Bezug(bezugstext(texts(), it)) }
        val an = (nachricht.to + nachricht.cc).joinToString(", ") { name(it) }
        if (an.isNotEmpty()) {
            Text(
                stringResource(R.string.to_recipients, an),
                style = MaterialTheme.typography.bodySmall,
                color = gedaempft,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** Eine bekannte Nachricht als Zeile: Absender, Zeit, Anfang des Textes. Antippen klappt auf. */
@Composable
internal fun Zugeklappt(
    nachricht: MessageInfo,
    bezug: MessageInfo?,
    place: RailPlace,
    aufklappen: () -> Unit,
) {
    val gewicht = if (nachricht.unread) FontWeight.Bold else FontWeight.Normal
    val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier
            .fillMaxWidth()
            .background(ownBackground(nachricht))
            .clickable(onClickLabel = stringResource(R.string.expand), onClick = aufklappen)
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
    nachricht: MessageInfo,
    bezug: MessageInfo?,
    gewicht: FontWeight,
    gedaempft: Color,
) {
    Column {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (nachricht.unread) Box(Modifier.size(8.dp).background(zusatzfarben.ungelesen, CircleShape))
            Absender(nachricht, Modifier.weight(1f)) {
                Text(name(nachricht.from), fontWeight = gewicht, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text(
                clockTime(texts(), nachricht.sentAt),
                style = MaterialTheme.typography.labelMedium,
                color = gedaempft,
            )
        }
        bezug?.let { Bezug(bezugstext(texts(), it)) }
        Text(
            vorschau(nachricht.body),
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
            .clickable(onClickLabel = stringResource(R.string.show_all), onClick = oeffnen)
            .heightIn(min = BUNDLE_ROW)
            .rail(railColor(), place.first, place.last, BUNDLE_ROW / 2)
            .padding(start = CONTENT_START, end = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, tint = gedaempft)
        Text(
            pluralStringResource(R.plurals.more_messages, anzahl, anzahl),
            style = MaterialTheme.typography.labelLarge,
            color = gedaempft,
        )
    }
}

/** Der Name, bei eigenen Nachrichten mit „Du“ dahinter. Ein langer Name weicht der Marke. */
@Composable
private fun Absender(
    nachricht: MessageInfo,
    modifier: Modifier,
    name: @Composable () -> Unit,
) {
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f, fill = false)) { name() }
        if (nachricht.fromMe) DuMarke()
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
        Text(
            stringResource(R.string.you_mark),
            style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.padding(horizontal = 5.dp),
        )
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

internal fun name(adresse: Address): String = adresse.name?.takeIf { it.isNotBlank() } ?: adresse.address

/** „12 KB", „3,4 MB" — für die Anhangsliste; das Komma nach der Sprache der App („3.4 MB"). */
internal fun groesse(
    texts: Texts,
    bytes: ULong,
): String {
    val kb = bytes.toDouble() / KIBI
    return when {
        kb < 1 -> "$bytes B"
        kb < KIBI -> "${kb.toInt()} KB"
        else -> "%.1f MB".format(texts.locale, kb / KIBI)
    }
}

private const val KIBI = 1024.0

/** So kräftig wie am Desktop. */
private const val MARKENGRUND = 0.12f
private const val MARKENRAND = 0.4f
