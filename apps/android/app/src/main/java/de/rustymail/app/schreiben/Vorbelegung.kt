package de.rustymail.app.schreiben

import de.rustymail.app.ui.zitatZeit
import de.rustymail.kern.Adresse
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Zitat
import java.time.ZoneId

// Was der Desktop in apps/desktop (zitat_einleiten, vorbelegung,
// ohne_eigenen_text) tut, für Android: Das Datum formatiert jede Oberfläche
// selbst, der Kern liefert die Teile (`Zitat`).

/** „Name <adresse>", ein Komma im Namen in Anführungszeichen. */
internal fun adresseLesbar(adresse: Adresse): String {
    val name = adresse.name
    return when {
        name.isNullOrBlank() || name == adresse.adresse -> adresse.adresse
        name.contains(',') -> "\"$name\" <${adresse.adresse}>"
        else -> "$name <${adresse.adresse}>"
    }
}

internal fun adressfeld(adressen: List<Adresse>): String = adressen.joinToString(", ", transform = ::adresseLesbar)

/** Die Zeile über dem Zitat samt Zitat, für „Nur Text“. */
internal fun zitatEinleiten(
    art: Schreibart,
    zitat: Zitat,
    zone: ZoneId = ZoneId.systemDefault(),
): String = "${zitatKopf(art, zitat, zone)}\n${zitat.text}"

/**
 * Die Zeile über dem Zitat, bei Weiterleitungen der Kopf der
 * weitergeleiteten Nachricht. Formatiert geht sie an `zitat_dokument`.
 */
internal fun zitatKopf(
    art: Schreibart,
    zitat: Zitat,
    zone: ZoneId = ZoneId.systemDefault(),
): String {
    val datum = zitatZeit(zitat.gesendetAm, zone)
    return if (art == Schreibart.WEITERLEITEN) {
        buildString {
            append("---------- Weitergeleitete Nachricht ----------\n")
            append("Von: ${adresseLesbar(zitat.von)}\n")
            append("Datum: $datum\n")
            append("Betreff: ${zitat.betreff}\n")
            append("An: ${adressfeld(zitat.an)}\n")
            if (zitat.kopie.isNotEmpty()) append("Kopie: ${adressfeld(zitat.kopie)}\n")
        }
    } else {
        "Am $datum schrieb ${adresseLesbar(zitat.von)}:"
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
    art: Schreibart,
    text: String,
): Boolean {
    val rein = text.trim()
    return rein.isEmpty() || (art == Schreibart.NEU && rein.startsWith("-- \n"))
}

/**
 * Nichts eingetragen: kein Kopffeld und kein eigener Text. Wie `leer` im
 * Desktop (apps/desktop/src/entwuerfe.rs) — ein Betreff allein ist Inhalt.
 */
internal fun ohneInhalt(inhalt: Entwurfsinhalt): Boolean =
    listOf(inhalt.an, inhalt.kopie, inhalt.blindkopie, inhalt.betreff).all { it.isBlank() } &&
        ohneEigenenText(inhalt.art, inhalt.text)
