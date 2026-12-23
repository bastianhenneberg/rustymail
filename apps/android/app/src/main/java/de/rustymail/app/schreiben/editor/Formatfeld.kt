package de.rustymail.app.schreiben.editor

import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange

/**
 * Ein Textfeld des Editors: das Compose-Textfeld ([zustand]) und daneben
 * das Modell der Auszeichnung ([formtext]). Getippt wird frei im Textfeld;
 * das Modell zieht nach jeder Änderung nach ([Formtext.abgleichen]), die
 * Darstellung legt die Auszeichnung beim Zeichnen darüber
 * ([darstellen]) — im Text selbst stehen nur Zeichen.
 *
 * [beiAenderung] meldet jede Änderung an Text oder Form, vor ihr (für
 * Rückgängig: [vorAenderung] bekommt, ob getippt wurde).
 */
@Stable
class Formatfeld(
    // Not named like the property: the lambdas below would keep this one for good.
    initial: Formtext,
    private val vorAenderung: (Formatfeld, getippt: Boolean) -> Unit = { _, _ -> },
    private val beiAenderung: () -> Unit = {},
) {
    var formtext: Formtext = initial
        private set

    /** Die Schreibmarke beginnt oben: Dort schreibt man, über Signatur und Zitat. */
    val zustand = TextFieldState(initial.text, TextRange(0))

    /** Zählt Änderungen, die nur die Form betreffen — die Darstellung liest sie und zeichnet neu. */
    var fassung by mutableIntStateOf(0)
        private set

    /** Die [fassung], die zuletzt gezeichnet wurde. */
    internal var gezeichnet = -1
        private set

    /** Was die letzte Darstellung ausgerechnet hat — für Zitatbalken und Bilder. */
    internal var ausgabe: Ausgabe = Ausgabe.LEER

    /** Das zuletzt gesetzte Textlayout (der dargestellten Fassung). */
    internal var layout: (() -> TextLayoutResult?)? = null

    /** Setzt die Oberfläche: Schriftgröße, Farben, Breite. Ändert er sich, wird neu dargestellt. */
    internal var stil: Feldstil? by mutableStateOf(null)

    /** Where a suggestion left gaps (`[Datum]`), in [formtext]; drawn, never stored. */
    internal var gaps: List<IntRange> by mutableStateOf(emptyList())

    val eingabe =
        InputTransformation {
            val neu = asCharSequence()
            // Ein Bildzeichen kommt nur über „Bild einfügen“, nie von der Tastatur.
            val d = Unterschied.von(formtext.text, neu)
            if (neu.subSequence(d.anfang, d.neuesEnde).contains(BILDZEICHEN)) {
                revertAllChanges()
                return@InputTransformation
            }
            vorAenderung(this@Formatfeld, true)
            if (formtext.eingabeAbfangen(neu)) {
                revertAllChanges()
                fassung++
                beiAenderung()
                return@InputTransformation
            }
            formtext.abgleichen(neu)
            beiAenderung()
        }

    /**
     * Compose ruft das auch mit früheren Fassungen des Textes auf (für die
     * Eingabemethode). Darum ändert die Darstellung das Modell nie: Passt
     * der Text nicht zu ihm, bleibt er für diesen Aufruf ohne Auszeichnung.
     */
    val darstellung =
        OutputTransformation {
            // Gelesen, damit eine reine Formänderung neu zeichnet.
            gezeichnet = fassung
            val stil = stil ?: return@OutputTransformation
            if (!formtext.text.contentEquals(asCharSequence())) return@OutputTransformation
            ausgabe = darstellen(this, formtext, stil, gaps).copy(sichtbar = asCharSequence().toString())
        }

    /**
     * Was beim Kopieren in die Zwischenablage geht. [kopiert] ist ein Stück
     * der Darstellung; deren Listenmarken fallen weg, und aus den
     * unsichtbaren Absatzumbrüchen werden wieder Zeilen ([alsAblagetext]).
     */
    fun ablagetext(kopiert: CharSequence): String {
        val text = kopiert.toString()
        val sichtbar = ausgabe.sichtbar
        val ab = if (text.isEmpty()) -1 else sichtbar.indexOf(text)
        if (ab < 0) return alsAblagetext(text)
        val bis = ab + text.length
        val ohneMarken =
            buildString {
                var i = ab
                for (z in ausgabe.zeilenanfaenge.indices) {
                    val von = maxOf(ausgabe.zeilenanfaenge[z], i)
                    val nach = minOf(ausgabe.zeilenanfaenge[z] + ausgabe.marken[z], bis)
                    if (von >= nach) continue
                    append(sichtbar, i, von)
                    i = nach
                }
                append(sichtbar, i, bis)
            }
        return alsAblagetext(ohneMarken)
    }

    /**
     * Was nicht über die Eingabe kam (Rückgängig der Plattform, Tastenkürzel
     * einer Hardware-Tastatur), zieht das Modell hier nach. Die Oberfläche
     * ruft das nach jeder Änderung von [zustand].
     */
    fun nachziehen() {
        val jetzt = zustand.text
        if (formtext.text.contentEquals(jetzt)) return
        vorAenderung(this, true)
        formtext.abgleichen(jetzt)
        fassung++
        beiAenderung()
    }

    val auswahl: TextRange get() = zustand.selection

    /**
     * Ändert das Modell mit [aenderung] und bringt das Textfeld auf seinen
     * Text. [aenderung] gibt die neue Stelle der Schreibmarke zurück, oder
     * `null`, wenn sie bleibt.
     */
    fun aendern(aenderung: Formtext.(von: Int, bis: Int) -> Int?) {
        vorAenderung(this, false)
        val vorher = zustand.selection
        val marke = formtext.aenderung(vorher.min, vorher.max)
        textNachziehen(marke?.let { TextRange(it) })
        fassung++
        beiAenderung()
    }

    /** Setzt Modell und Text auf einen früheren Stand (Rückgängig). */
    fun setzen(
        neu: Formtext,
        auswahl: TextRange,
    ) {
        formtext = neu
        textNachziehen(auswahl)
        fassung++
        beiAenderung()
    }

    /** Ersetzt im Textfeld nur, was sich unterscheidet — Rest und Eingabemethode bleiben ruhig. */
    private fun textNachziehen(auswahl: TextRange?) {
        val alt = zustand.text
        val neu = formtext.text
        if (!alt.contentEquals(neu)) {
            val d = Unterschied.von(alt, neu)
            zustand.edit {
                replace(d.anfang, d.altesEnde, neu.substring(d.anfang, d.neuesEnde))
                if (auswahl != null) selection = auswahl.begrenzt(neu.length)
            }
        } else if (auswahl != null) {
            zustand.edit { selection = auswahl.begrenzt(neu.length) }
        }
    }

    /** Die Form, mit der an der Schreibmarke getippt würde — für die Werkzeugleiste. */
    fun formAnMarke(): Zeichenform = formtext.tippformBei(zustand.selection.min)

    fun blockAnMarke(): Blockform = formtext.bloecke[formtext.zeileBei(zustand.selection.min)]
}

private fun TextRange.begrenzt(laenge: Int): TextRange = TextRange(start.coerceIn(0, laenge), end.coerceIn(0, laenge))

/**
 * Wo die dargestellte Fassung von der getippten abweicht: Listenmarken
 * stehen nur in der Darstellung. Je Zeile ihr Anfang in der Darstellung,
 * dazu die Stellen der Bilder dort.
 */
internal data class Ausgabe(
    val zeilenanfaenge: IntArray,
    val zeilenenden: IntArray,
    val zitat: IntArray,
    val bilder: List<Pair<Int, de.rustymail.core.InlineImage>>,
    /** Länge der Listenmarke am Anfang jeder Zeile (0 ohne Marke). */
    val marken: IntArray = IntArray(zeilenanfaenge.size),
    /** Der dargestellte Text selbst. */
    val sichtbar: String = "",
) {
    companion object {
        val LEER = Ausgabe(IntArray(0), IntArray(0), IntArray(0), emptyList())
    }

    override fun equals(other: Any?): Boolean = this === other

    override fun hashCode(): Int = System.identityHashCode(this)
}

/**
 * Dargestellter Text als schlichter Text: die unsichtbaren Absatzumbrüche
 * wieder als `\n`, ohne Platzhalter für Bilder.
 */
private fun alsAblagetext(dargestellt: CharSequence): String =
    dargestellt
        .toString()
        .replace(UNSICHTBAR, "\n")
        .replace(BILDZEICHEN.toString(), "")
