package de.rustymail.app.schreiben.editor

import android.graphics.BitmapFactory
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.TextRange
import de.rustymail.core.ComposeBlock
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.DocumentGap
import de.rustymail.core.DocumentRange
import de.rustymail.core.EmbeddedImage

/** Ein Teil des Editors zur Laufzeit: ein Textfeld oder ein bewahrter Block. */
sealed interface Editorteil {
    class Feld(
        val feld: Formatfeld,
    ) : Editorteil

    class Bewahrt(
        val block: ComposeBlock,
    ) : Editorteil
}

/**
 * Der formatierte Editor einer Mail oder einer Signatur — plattformnah
 * bedient, aber die Wahrheit ist das `Schreibdokument` ([dokument]).
 *
 * Er besteht aus Teilen ([teile]): Textfelder für alles Bearbeitbare,
 * dazwischen bewahrte Blöcke (Tabellen, Layout), die als Ganzes stehen
 * bleiben oder gehen. Die Werkzeugleiste wirkt auf das Feld mit dem Fokus
 * ([aktiv]).
 *
 * [beiAenderung] meldet jede Änderung — der Besitzer sichert danach.
 *
 * Viele Funktionen, weil jeder Knopf der Leiste eine ist; aufgeteilt müsste
 * der Zustand (Teile, Fokus, Verlauf, Bilder) zwischen Klassen geteilt werden.
 */
@Suppress("TooManyFunctions")
@Stable
class Schreibeditor(
    dokument: ComposeDocument,
    bilder: List<ComposeImage> = emptyList(),
    private val beiAenderung: () -> Unit = {},
    /** Was als Link-Ziel getippt wurde, als Ziel — oder `null` (im Kern `verweis_vervollstaendigen`). */
    val verweisPruefen: (String) -> String? = { null },
    /** The link target a text itself names, or `null` (the core's `suggest_link`). */
    val suggestLink: (String) -> String? = { null },
    /** Where the assistant left gaps (the core's `document_gaps`); a signature has none. */
    private val gapsOf: (ComposeDocument) -> List<DocumentGap> = { emptyList() },
) {
    val teile = mutableStateListOf<Editorteil>()

    /** Das Feld, auf das die Werkzeugleiste wirkt: das zuletzt fokussierte. */
    var aktiv: Formatfeld? by mutableStateOf(null)

    /** Die Bilder, auf die das Dokument zeigen kann, nach Content-ID. */
    private val bilderNachId = LinkedHashMap<String, ComposeImage>()

    /** Eingefügte Bilder, die der Besitzer noch ablegen muss (Entwurf, Signatur). */
    private val neu = LinkedHashSet<String>()

    private val grafiken = HashMap<String, ImageBitmap?>()

    /** Zählt Änderungen; die Oberfläche liest ihn für „Rückgängig möglich“. */
    var fassung by mutableIntStateOf(0)
        private set

    /** The gaps as they read, for the label above a suggestion. */
    var gapNames: List<String> by mutableStateOf(emptyList())
        private set

    private val zurueck = ArrayDeque<Schnappschuss>()
    private val vor = ArrayDeque<Schnappschuss>()
    private var tippenSeit = 0L
    private var zuletztGetippt: Formatfeld? = null

    init {
        bilder.forEach { bilderNachId[it.contentId] = it }
        aufbauen(teile(dokument))
        markGaps()
    }

    // --- Dokument -----------------------------------------------------------

    fun dokument(): ComposeDocument = dokument(teile.map(::alsTeil))

    /** Ersetzt den ganzen Inhalt (Import einer Signatur, Umschalten). Rückgängig bleibt möglich. */
    fun laden(
        dokument: ComposeDocument,
        bilder: List<ComposeImage> = emptyList(),
    ) {
        merken()
        bilderDazu(bilder, alsNeu = true)
        aufbauen(teile(dokument))
        geaendert()
    }

    /** The selection in the field with the focus, as the core counts; `null` without one. */
    fun selection(): DocumentRange? {
        val feld = aktiv
        val index = teile.indexOfFirst { it is Editorteil.Feld && it.feld === feld }
        if (feld == null || index < 0 || feld.auswahl.collapsed) return null
        val first = teile.take(index).sumOf(::blockCount)
        val starts = feld.formtext.zeilenanfaenge()
        val from = feld.formtext.zeileBei(feld.auswahl.min)
        val until = feld.formtext.zeileBei(feld.auswahl.max)
        return DocumentRange(
            (first + from).toUInt(),
            (feld.auswahl.min - starts[from]).toUInt(),
            (first + until).toUInt(),
            (feld.auswahl.max - starts[until]).toUInt(),
        )
    }

    /** Puts the revised document in, as one step: fields that stay the same keep focus and cursor. */
    fun revise(document: ComposeDocument) {
        merken()
        val here = schnappschuss()
        wiederherstellen(here.copy(teile = teile(document), auswahl = TextRange(here.auswahl.max)))
        geaendert()
    }

    /** A suggested reply at the very top, above signature and quote, as one step. */
    fun insertAtTop(document: ComposeDocument) {
        val feld = (teile.firstOrNull() as? Editorteil.Feld)?.feld ?: return
        feld.zustand.edit { selection = TextRange.Zero }
        aktiv = feld
        feld.aendern { _, _ ->
            einsetzen(0, 0, formtext(document.blocks))
            0
        }
    }

    /** Ohne eigenen Inhalt: nur leere Absätze. */
    fun istLeer(): Boolean = teile.all { it is Editorteil.Feld && it.feld.formtext.istLeer() }

    /** Ganz ohne Text und Form (auch keine Listenmarke): Platz für den Hinweis, was hineingehört. */
    fun istUnberuehrt(): Boolean {
        val feld = (teile.singleOrNull() as? Editorteil.Feld)?.feld
        // [fassung] gelesen, weil Compose die Form der Zeilen nicht beobachtet.
        return fassung >= 0 && feld != null && feld.zustand.text.isEmpty() && feld.blockAnMarke() == Blockform()
    }

    /** Bilder, die eingefügt und noch nicht abgelegt sind, soweit das Dokument noch auf sie zeigt. */
    fun neueBilder(): List<ComposeImage> {
        val benutzt = dokument().blocks.flatMap { b -> b.runs.mapNotNull { it.image?.contentId } }.toSet()
        return neu.filter { it in benutzt }.mapNotNull { bilderNachId[it] }
    }

    /** Der Besitzer hat sie abgelegt. */
    fun bilderAbgelegt(bilder: List<ComposeImage>) {
        bilder.forEach { neu.remove(it.contentId) }
    }

    fun bilderDazu(
        bilder: List<ComposeImage>,
        alsNeu: Boolean,
    ) {
        for (bild in bilder) {
            bilderNachId[bild.contentId] = bild
            grafiken.remove(bild.contentId)
            if (alsNeu) neu += bild.contentId
        }
    }

    fun bild(contentId: String): ComposeImage? = bilderNachId[contentId]

    /** Breite und Höhe der Datei in Pixeln. */
    fun bildmasse(contentId: String): Pair<Int, Int>? = grafik(contentId)?.let { it.width to it.height }

    /** Das Bild zum Zeichnen; einmal entschlüsselt, dann gemerkt. */
    fun grafik(contentId: String): ImageBitmap? =
        grafiken.getOrPut(contentId) {
            bilderNachId[contentId]?.content?.let { bytes ->
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }
        }

    // --- Werkzeugleiste -----------------------------------------------------

    /** Wendet [aenderung] auf das aktive Feld an. */
    fun anwenden(aenderung: Formtext.(von: Int, bis: Int) -> Int?) {
        val feld = aktiv ?: teile.firstNotNullOfOrNull { (it as? Editorteil.Feld)?.feld } ?: return
        feld.aendern(aenderung)
    }

    fun merkmal(merkmal: Merkmal) = anwenden { von, bis -> merkmalUmschalten(von, bis, merkmal).let { null } }

    /** Fügt ein vorbereitetes Bild (`bild_vorbereiten`) an der Schreibmarke ein. */
    fun bildEinfuegen(eingebettet: EmbeddedImage) {
        bilderDazu(listOf(eingebettet.image), alsNeu = true)
        val teil = Formtext(BILDZEICHEN.toString(), listOf(Zeichenform(bild = eingebettet.inline)))
        anwenden { von, bis -> einsetzen(von, bis, teil) }
    }

    /**
     * Fügt ein Dokument (bereinigtes HTML aus der Zwischenablage) an der
     * Schreibmarke ein. Bringt es bewahrte Blöcke mit, wird das Feld dort
     * geteilt.
     */
    fun einfuegen(
        dokument: ComposeDocument,
        bilder: List<ComposeImage>,
    ) {
        val feld = aktiv
        val index = teile.indexOfFirst { it is Editorteil.Feld && it.feld === feld }
        if (feld == null || index < 0) return
        bilderDazu(bilder, alsNeu = true)
        val eingefuegt = teile(dokument)
        val einzeln = eingefuegt.singleOrNull() as? Teil.Text
        if (einzeln != null) {
            feld.aendern { von, bis -> einsetzen(von, bis, einzeln.formtext) }
        } else {
            mitBewahrtenEinfuegen(feld, index, eingefuegt)
        }
    }

    /** Das Feld an der Schreibmarke wird geteilt, die bewahrten Blöcke kommen dazwischen. */
    private fun mitBewahrtenEinfuegen(
        feld: Formatfeld,
        index: Int,
        eingefuegt: List<Teil>,
    ) {
        merken()
        val auswahl = feld.auswahl
        val (kopf, schwanz) = feld.formtext.teilen(auswahl.min, auswahl.max)
        val neu = mutableListOf<Teil>()
        var vorne: Formtext? = kopf
        for (teil in eingefuegt) {
            when (teil) {
                is Teil.Text -> {
                    vorne = vorne?.also { it.anhaengenImAbsatz(teil.formtext) } ?: teil.formtext
                }

                is Teil.Bewahrt -> {
                    vorne?.let { neu += Teil.Text(it) }
                    vorne = null
                    neu += teil
                }
            }
        }
        val marke: Int
        if (vorne != null) {
            marke = vorne.text.length
            vorne.anhaengenImAbsatz(schwanz)
            neu += Teil.Text(vorne)
        } else {
            marke = 0
            neu += Teil.Text(schwanz)
        }
        teile.removeAt(index)
        teile.addAll(index, neu.map(::alsEditorteil))
        aktiv = (teile[index + neu.size - 1] as? Editorteil.Feld)?.feld
        aktiv?.zustand?.edit { selection = TextRange(marke) }
        geaendert()
    }

    /** Ein bewahrter Block geht als Ganzes. Die Felder davor und danach werden eines. */
    fun bewahrtEntfernen(block: Editorteil.Bewahrt) {
        val index = teile.indexOf(block)
        if (index < 0) return
        merken()
        teile.removeAt(index)
        val davor = teile.getOrNull(index - 1) as? Editorteil.Feld
        val danach = teile.getOrNull(index) as? Editorteil.Feld
        if (davor != null && danach != null) {
            val zusammen = davor.feld.formtext.kopie()
            zusammen.anhaengenAlsAbsaetze(danach.feld.formtext)
            teile.removeAt(index)
            teile[index - 1] = alsEditorteil(Teil.Text(zusammen))
        }
        if (teile.none { it is Editorteil.Feld }) teile += alsEditorteil(Teil.Text(Formtext()))
        geaendert()
    }

    /** Unter einem bewahrten Block, auf den kein Text folgt: ein leerer Absatz zum Weiterschreiben. */
    fun absatzDanach(block: Editorteil.Bewahrt) {
        val index = teile.indexOf(block)
        if (index < 0 || teile.getOrNull(index + 1) is Editorteil.Feld) return
        merken()
        teile.add(index + 1, alsEditorteil(Teil.Text(Formtext())))
        geaendert()
    }

    /**
     * Ein Tipp unter den Text: die Schreibmarke ans Ende des letzten Felds.
     * Endet der Editor mit einem bewahrten Block, kommt erst ein Absatz danach.
     * Gibt das Feld zurück, das den Fokus bekommen soll.
     */
    fun ansEnde(): Formatfeld? {
        (teile.lastOrNull() as? Editorteil.Bewahrt)?.let(::absatzDanach)
        val feld = (teile.lastOrNull() as? Editorteil.Feld)?.feld ?: return null
        aktiv = feld
        feld.zustand.edit { selection = TextRange(length) }
        return feld
    }

    // --- Rückgängig ---------------------------------------------------------

    val kannZurueck: Boolean get() = fassung >= 0 && zurueck.isNotEmpty()
    val kannVor: Boolean get() = fassung >= 0 && vor.isNotEmpty()

    fun rueckgaengig() = springen(zurueck, vor)

    fun wiederholen() = springen(vor, zurueck)

    private fun springen(
        von: ArrayDeque<Schnappschuss>,
        nach: ArrayDeque<Schnappschuss>,
    ) {
        val ziel = von.removeLastOrNull() ?: return
        nach.addLast(schnappschuss())
        zuletztGetippt = null
        wiederherstellen(ziel)
        geaendert()
    }

    private data class Schnappschuss(
        val teile: List<Teil>,
        val aktiv: Int,
        val auswahl: TextRange,
    )

    private fun schnappschuss(): Schnappschuss {
        val index = teile.indexOfFirst { it is Editorteil.Feld && it.feld === aktiv }
        return Schnappschuss(
            teile.map { alsTeil(it).kopiert() },
            index,
            aktiv?.auswahl ?: TextRange.Zero,
        )
    }

    /** Vor einer Änderung: den Stand merken. Tippen in einem Zug ist ein Schritt. */
    private fun merken(
        feld: Formatfeld? = null,
        getippt: Boolean = false,
    ) {
        val jetzt = System.currentTimeMillis()
        if (getippt && feld === zuletztGetippt && jetzt - tippenSeit < TIPPZUG_MS) {
            tippenSeit = jetzt
            return
        }
        zuletztGetippt = if (getippt) feld else null
        tippenSeit = jetzt
        zurueck.addLast(schnappschuss())
        if (zurueck.size > SCHRITTE) zurueck.removeFirst()
        vor.clear()
    }

    private fun wiederherstellen(stand: Schnappschuss) {
        val gleichGebaut =
            stand.teile.size == teile.size && stand.teile.zip(teile).all { (a, b) -> gleichArtig(a, b) }
        if (gleichGebaut) {
            // Dieselben Felder behalten — sonst ginge der Fokus und mit ihm die Tastatur.
            stand.teile.zip(teile).forEachIndexed { i, (a, b) ->
                if (a !is Teil.Text || b !is Editorteil.Feld) return@forEachIndexed
                val hierDieMarke = i == stand.aktiv
                if (hierDieMarke || !gleich(a.formtext, b.feld.formtext)) {
                    b.feld.setzen(a.formtext.kopie(), if (hierDieMarke) stand.auswahl else b.feld.auswahl)
                }
            }
        } else {
            aufbauen(stand.teile.map { if (it is Teil.Text) Teil.Text(it.formtext.kopie()) else it })
            (teile.getOrNull(stand.aktiv) as? Editorteil.Feld)?.feld?.let { feld ->
                aktiv = feld
                feld.zustand.edit { selection = stand.auswahl }
            }
        }
    }

    private fun gleichArtig(
        stand: Teil,
        jetzt: Editorteil,
    ) = when (stand) {
        is Teil.Text -> jetzt is Editorteil.Feld
        is Teil.Bewahrt -> jetzt is Editorteil.Bewahrt && stand.block == jetzt.block
    }

    private fun gleich(
        a: Formtext,
        b: Formtext,
    ) = a.text == b.text && a.formen == b.formen && a.bloecke == b.bloecke

    // --- Aufbau -------------------------------------------------------------

    private fun aufbauen(neu: List<Teil>) {
        teile.clear()
        teile.addAll(neu.map(::alsEditorteil))
        aktiv = teile.firstNotNullOfOrNull { (it as? Editorteil.Feld)?.feld }
    }

    private fun alsEditorteil(teil: Teil): Editorteil =
        when (teil) {
            is Teil.Text -> {
                Editorteil.Feld(
                    Formatfeld(
                        teil.formtext,
                        vorAenderung = { feld, getippt -> merken(feld, getippt) },
                        beiAenderung = ::geaendert,
                    ),
                )
            }

            is Teil.Bewahrt -> {
                Editorteil.Bewahrt(teil.block)
            }
        }

    private fun alsTeil(teil: Editorteil): Teil =
        when (teil) {
            is Editorteil.Feld -> Teil.Text(teil.feld.formtext)
            is Editorteil.Bewahrt -> Teil.Bewahrt(teil.block)
        }

    private fun blockCount(teil: Editorteil) = if (teil is Editorteil.Feld) teil.feld.formtext.bloecke.size else 1

    /** Asks the core only if there is a bracket at all: this runs with every key. */
    private fun markGaps() {
        val felder = teile.filterIsInstance<Editorteil.Feld>()
        val gaps = if (felder.any { '[' in it.feld.formtext.text }) gapsOf(dokument()) else emptyList()
        gapNames = gaps.map { it.text }
        var first = 0
        for (teil in teile) {
            val count = blockCount(teil)
            if (teil is Editorteil.Feld) {
                val starts = teil.feld.formtext.zeilenanfaenge()
                teil.feld.gaps =
                    gaps.filter { it.block.toInt() in first until first + count }.map {
                        val start = starts[it.block.toInt() - first]
                        start + it.from.toInt() until start + it.until.toInt()
                    }
            }
            first += count
        }
    }

    private fun geaendert() {
        markGaps()
        fassung++
        beiAenderung()
    }

    private companion object {
        /** Tippen ohne längere Pause ist ein Schritt für Rückgängig. */
        const val TIPPZUG_MS = 1500L
        const val SCHRITTE = 200
    }
}

private fun Teil.kopiert(): Teil = if (this is Teil.Text) Teil.Text(formtext.kopie()) else this
