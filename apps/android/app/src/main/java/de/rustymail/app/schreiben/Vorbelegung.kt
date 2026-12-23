package de.rustymail.app.schreiben

import de.rustymail.app.ui.zitatZeit
import de.rustymail.core.Address
import de.rustymail.core.ComposeKind
import de.rustymail.core.DraftContent
import de.rustymail.core.Quote
import java.time.ZoneId

// Was der Desktop in apps/desktop (zitat_einleiten, vorbelegung,
// ohne_eigenen_text) tut, für Android: Das Datum formatiert jede Oberfläche
// selbst, der Kern liefert die Teile (`Zitat`).

/** „Name <adresse>", ein Komma im Namen in Anführungszeichen. */
internal fun adresseLesbar(adresse: Address): String {
    val name = adresse.name
    return when {
        name.isNullOrBlank() || name == adresse.address -> adresse.address
        name.contains(',') -> "\"$name\" <${adresse.address}>"
        else -> "$name <${adresse.address}>"
    }
}

internal fun adressfeld(adressen: List<Address>): String = adressen.joinToString(", ", transform = ::adresseLesbar)

/** Die Zeile über dem Zitat samt Zitat, für „Nur Text“. */
internal fun zitatEinleiten(
    art: ComposeKind,
    zitat: Quote,
    zone: ZoneId = ZoneId.systemDefault(),
): String = "${zitatKopf(art, zitat, zone)}\n${zitat.text}"

/**
 * Die Zeile über dem Zitat, bei Weiterleitungen der Kopf der
 * weitergeleiteten Nachricht. Formatiert geht sie an `zitat_dokument`.
 */
internal fun zitatKopf(
    art: ComposeKind,
    zitat: Quote,
    zone: ZoneId = ZoneId.systemDefault(),
): String {
    val datum = zitatZeit(zitat.sentAt, zone)
    return if (art == ComposeKind.FORWARD) {
        buildString {
            append("---------- Weitergeleitete Nachricht ----------\n")
            append("Von: ${adresseLesbar(zitat.from)}\n")
            append("Datum: $datum\n")
            append("Betreff: ${zitat.subject}\n")
            append("An: ${adressfeld(zitat.to)}\n")
            if (zitat.cc.isNotEmpty()) append("Kopie: ${adressfeld(zitat.cc)}\n")
        }
    } else {
        "Am $datum schrieb ${adresseLesbar(zitat.from)}:"
    }
}

/**
 * Womit das Textfeld beginnt: oben Platz zum Schreiben, darunter die
 * Signatur, bei Antworten zuletzt das Zitat.
 */
internal fun vorbelegung(
    signatur: String?,
    zitat: String?,
): String = listOfNotNull(signatur, zitat).joinToString("") { "\n\n$it" }

/** Nichts geschrieben. In einer neuen Mail zählt die Signatur allein nicht. */
internal fun ohneEigenenText(
    art: ComposeKind,
    text: String,
): Boolean {
    val rein = text.trim()
    return rein.isEmpty() || (art == ComposeKind.NEW && rein.startsWith("-- \n"))
}

/**
 * Nichts eingetragen: kein Kopffeld und kein eigener Text. Wie `leer` im
 * Desktop (apps/desktop/src/entwuerfe.rs) — ein Betreff allein ist Inhalt.
 */
internal fun ohneInhalt(inhalt: DraftContent): Boolean =
    listOf(inhalt.to, inhalt.cc, inhalt.bcc, inhalt.subject).all { it.isBlank() } &&
        ohneEigenenText(inhalt.kind, inhalt.text)
