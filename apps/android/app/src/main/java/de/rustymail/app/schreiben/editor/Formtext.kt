package de.rustymail.app.schreiben.editor

import de.rustymail.core.BlockKind
import de.rustymail.core.FontSize
import de.rustymail.core.InlineImage
import de.rustymail.core.TextAlign

/**
 * Wie ein Zeichen ausgezeichnet ist. Ein Bild ist ein Zeichen (U+FFFC) mit
 * [bild]. Dieselben Merkmale wie ein `Lauf` des Kerns — nur je Zeichen,
 * damit das Textfeld frei tippen kann und die Auszeichnung mitwandert.
 */
data class Zeichenform(
    val fett: Boolean = false,
    val kursiv: Boolean = false,
    val unterstrichen: Boolean = false,
    val durchgestrichen: Boolean = false,
    /** `#rrggbb`, klein geschrieben, wie im Kern. */
    val farbe: String? = null,
    val verweis: String? = null,
    val bild: InlineImage? = null,
) {
    fun mit(
        merkmal: Merkmal,
        wert: Boolean,
    ): Zeichenform =
        when (merkmal) {
            Merkmal.FETT -> copy(fett = wert)
            Merkmal.KURSIV -> copy(kursiv = wert)
            Merkmal.UNTERSTRICHEN -> copy(unterstrichen = wert)
            Merkmal.DURCHGESTRICHEN -> copy(durchgestrichen = wert)
        }

    fun hat(merkmal: Merkmal): Boolean =
        when (merkmal) {
            Merkmal.FETT -> fett
            Merkmal.KURSIV -> kursiv
            Merkmal.UNTERSTRICHEN -> unterstrichen
            Merkmal.DURCHGESTRICHEN -> durchgestrichen
        }

    companion object {
        val SCHLICHT = Zeichenform()
    }
}

/** Was sich in der Werkzeugleiste an- und abschalten lässt. */
enum class Merkmal { FETT, KURSIV, UNTERSTRICHEN, DURCHGESTRICHEN }

/** Die Form eines Absatzes: alles am `Schreibblock` ausser seinen Läufen. */
data class Blockform(
    val art: BlockKind = BlockKind.Paragraph,
    val zitat: UInt = 0u,
    val groesse: FontSize = FontSize.NORMAL,
    val ausrichtung: TextAlign = TextAlign.LEFT,
) {
    val listenebene: UInt?
        get() =
            when (val a = art) {
                is BlockKind.Bullet -> a.depth
                is BlockKind.Numbered -> a.depth
                else -> null
            }

    companion object {
        val ABSATZ = Blockform()
    }
}

/** Was die Werkzeugleiste als Absatzform anbietet — wie `Absatzform` im Kern. */
sealed interface Absatzform {
    data object Absatz : Absatzform

    data class Ueberschrift(
        val stufe: UInt,
    ) : Absatzform

    data object Aufzaehlung : Absatzform

    data object Nummeriert : Absatzform
}

/** Das Zeichen, das ein Bild im Text vertritt — dasselbe wie im Kern. */
const val BILDZEICHEN = '￼'

/**
 * Ein Zeilenumbruch innerhalb eines Absatzes (im Kern `\n` in einem Lauf,
 * aus `<br>`). Im Textfeld trennt `\n` die Absätze, also steht er hier als
 * U+2028. Compose setzt ihn nicht um — die Darstellung zeigt ihn als `\n`.
 */
const val ZEILENUMBRUCH = ' '

/** Wie der Kern: tiefer verschachtelt keine Liste, kein selbst gesetztes Zitat. */
private const val LISTENEBENE_HOECHSTENS = 5u
private const val ZITATEBENE_HOECHSTENS = 16u

/** Wie tief Eingefügtes höchstens zitiert ist — wie `dokument_einfuegen` im Kern. */
private const val ZITATEBENE_GRENZE = 64u

/**
 * Der bearbeitbare Text einer Strecke samt Auszeichnung — rein, ohne
 * Compose, damit er auf der JVM zu prüfen ist.
 *
 * - [text]: die Absätze, durch `\n` getrennt; Bilder als [BILDZEICHEN].
 * - [formen]: je Zeichen von [text] eine [Zeichenform].
 * - [bloecke]: je Absatz (Zeile) eine [Blockform]; immer eine mehr als `\n` im Text.
 *
 * Die Regeln beim Tippen (Eingabe in einem leeren Listenpunkt, Rücktaste am
 * Absatzanfang, mit welcher Auszeichnung weitergeschrieben wird) sind
 * dieselben wie in `mail_core::schreibdokument::bearbeiten`.
 *
 * Viele Funktionen, weil jede Formatierung der Leiste eine ist. Als
 * Erweiterungen in eigenen Dateien bräuchten sie Schreibzugriff auf [text],
 * der hier bewusst nur der Klasse zusteht.
 */
@Suppress("TooManyFunctions")
class Formtext(
    text: String = "",
    formen: List<Zeichenform> = List(text.length) { Zeichenform.SCHLICHT },
    bloecke: List<Blockform> = List(text.count { it == '\n' } + 1) { Blockform.ABSATZ },
) {
    var text: String = text
        private set
    val formen: ArrayList<Zeichenform> = ArrayList(formen)
    val bloecke: ArrayList<Blockform> = ArrayList(bloecke)

    /**
     * Mit dieser Form geht es an [Tippform.stelle] weiter — gesetzt, wenn
     * jemand ohne Auswahl „Fett“ drückt. Woanders getippt, gilt sie nicht.
     */
    var tippform: Tippform? = null

    data class Tippform(
        val stelle: Int,
        val form: Zeichenform,
    )

    init {
        // i18n: keep-start — invariants, never shown
        require(this.formen.size == text.length) { "je Zeichen eine Form" }
        require(this.bloecke.size == text.count { it == '\n' } + 1) { "je Zeile ein Block" }
        // i18n: keep-end
    }

    fun kopie(): Formtext = Formtext(text, formen, bloecke)

    // --- Orte ---------------------------------------------------------------

    /** Die Zeile (der Absatz), in der [stelle] steht. */
    fun zeileBei(stelle: Int): Int {
        var zeile = 0
        val bis = stelle.coerceIn(0, text.length)
        for (i in 0 until bis) if (text[i] == '\n') zeile++
        return zeile
    }

    /** Anfang jeder Zeile im Text. */
    fun zeilenanfaenge(): IntArray {
        val anfaenge = IntArray(bloecke.size)
        var zeile = 1
        for (i in text.indices) {
            if (text[i] == '\n') anfaenge[zeile++] = i + 1
        }
        return anfaenge
    }

    fun zeilenende(anfang: Int): Int = text.indexOf('\n', anfang).let { if (it < 0) text.length else it }

    private fun zeilenBereich(
        von: Int,
        bis: Int,
    ): IntRange {
        val (a, b) = geordnet(von, bis)
        return zeileBei(a)..zeileBei(b)
    }

    // --- Tippen -------------------------------------------------------------

    /**
     * Die Form, mit der an [stelle] getippt wird: wie das Zeichen davor, am
     * Absatzanfang wie das erste — aber ohne Verweis, wenn er hier endet,
     * und nie ein Bild. Wie `tippauszeichnung` im Kern.
     */
    fun tippformBei(stelle: Int): Zeichenform {
        tippform?.takeIf { it.stelle == stelle }?.let { return it.form }
        val anfang = if (stelle == 0) 0 else text.lastIndexOf('\n', stelle - 1) + 1
        val ende = zeilenende(anfang)
        val davor = (stelle - 1 downTo anfang).firstOrNull { formen[it].bild == null }
        val quelle =
            if (stelle > anfang && davor != null) {
                davor
            } else {
                (anfang until ende).firstOrNull { formen[it].bild == null }
            }
        var form = quelle?.let { formen[it].copy(bild = null) } ?: Zeichenform.SCHLICHT
        if (form.verweis != null) {
            val danach = formen.getOrNull(stelle)?.takeIf { stelle < ende }
            if (stelle == anfang || danach?.verweis != form.verweis) form = form.copy(verweis = null)
        }
        return form
    }

    /**
     * Prüft eine Eingabe, bevor sie gilt. Gibt `true` zurück, wenn sie
     * stattdessen die Form ändert und der Text bleiben soll:
     * - Eingabe in einem leeren Listenpunkt rückt aus, zuletzt ist er keiner mehr.
     * - Eingabe in einer leeren zitierten Zeile am Ende des Zitats verlässt eine Ebene.
     * - Rücktaste am Anfang eines Listenpunkts nimmt erst die Liste weg,
     *   am Anfang eines tiefer zitierten Absatzes erst eine Zitatebene.
     */
    fun eingabeAbfangen(neu: CharSequence): Boolean {
        val d = Unterschied.von(text, neu)
        val entfernt = text.substring(d.anfang, d.altesEnde)
        val eingefuegt = neu.subSequence(d.anfang, d.neuesEnde).toString()
        val zeile = zeileBei(d.anfang)
        val ersatz =
            when {
                eingefuegt == "\n" && entfernt.isEmpty() -> eingabeInLeererZeile(zeile)?.let { zeile to it }
                entfernt == "\n" && eingefuegt.isEmpty() -> ruecktasteAmAnfang(zeile + 1)?.let { zeile + 1 to it }
                else -> null
            }
        ersatz?.let { (z, block) -> bloecke[z] = block }
        return ersatz != null
    }

    private fun zeileLeer(zeile: Int): Boolean {
        val anfang = zeilenanfaenge()[zeile]
        return zeilenende(anfang) == anfang
    }

    /** Die neue Form einer leeren Zeile, in der Eingabe gedrückt wurde — oder null: dann eine neue Zeile. */
    private fun eingabeInLeererZeile(zeile: Int): Blockform? {
        val block = bloecke[zeile]
        val ebene = block.listenebene
        val naechster = bloecke.getOrNull(zeile + 1)
        val zitatEndet = block.zitat > 0u && (naechster == null || naechster.zitat < block.zitat)
        return when {
            !zeileLeer(zeile) -> null
            ebene == 0u -> block.copy(art = BlockKind.Paragraph)
            ebene != null && block.art is BlockKind.Bullet -> block.copy(art = BlockKind.Bullet(ebene - 1u))
            ebene != null -> block.copy(art = BlockKind.Numbered(ebene - 1u))
            zitatEndet -> block.copy(zitat = block.zitat - 1u)
            else -> null
        }
    }

    /** Die neue Form der Zeile, an deren Anfang die Rücktaste kam — oder null: dann verbinden. */
    private fun ruecktasteAmAnfang(zeile: Int): Blockform? {
        val block = bloecke.getOrNull(zeile)
        return when {
            block == null -> null
            block.listenebene != null -> block.copy(art = BlockKind.Paragraph)
            block.zitat > bloecke[zeile - 1].zitat -> block.copy(zitat = block.zitat - 1u)
            else -> null
        }
    }

    /**
     * Bringt das Modell auf den Text [neu], den das Textfeld jetzt hat —
     * egal, ob getippt, eingefügt, autokorrigiert oder rückgängig gemacht.
     * Was sich geändert hat, ergibt sich aus gemeinsamem Anfang und Ende.
     */
    fun abgleichen(neu: CharSequence) {
        if (text.contentEquals(neu)) return
        val d = Unterschied.von(text, neu)
        val form = tippformBei(d.anfang)
        val zeile = zeileBei(d.anfang)
        val zeileWarLeer = zeileLeer(zeile)
        val zeilenanfang = zeilenanfaenge()[zeile]
        val entfernteZeilen = (d.anfang until d.altesEnde).count { text[it] == '\n' }
        val eingefuegt = neu.subSequence(d.anfang, d.neuesEnde)
        val neueZeilen = eingefuegt.count { it == '\n' }

        // Zeichen
        formen.subList(d.anfang, d.altesEnde).clear()
        formen.addAll(d.anfang, List(eingefuegt.length) { form })

        // Absätze: verbundene fallen weg. Ein leerer oberer nimmt die Form des unteren an.
        if (entfernteZeilen > 0) {
            val unten = bloecke[zeile + entfernteZeilen]
            bloecke.subList(zeile + 1, zeile + 1 + entfernteZeilen).clear()
            if (zeileWarLeer && d.anfang == zeilenanfang) bloecke[zeile] = unten
        }
        // Geteilte kommen dazu, mit der Form des geteilten — eine Überschrift
        // setzt sich als Absatz fort. Wer am Anfang einer Überschrift Eingabe
        // drückt, schiebt sie nach unten.
        if (neueZeilen > 0) {
            val oben = bloecke[zeile]
            val amAnfang = d.anfang == zeilenanfang && entfernteZeilen == 0 && !zeileWarLeer
            val folge =
                if (oben.art is BlockKind.Heading) oben.copy(art = BlockKind.Paragraph) else oben
            if (amAnfang && oben.art is BlockKind.Heading && neueZeilen == 1) {
                bloecke[zeile] = folge
                bloecke.add(zeile + 1, oben)
            } else {
                bloecke.addAll(zeile + 1, List(neueZeilen) { folge })
            }
        }
        text = neu.toString()
        tippform = tippform?.takeIf { it.stelle == d.anfang }?.copy(stelle = d.neuesEnde)
    }

    // --- Ersetzen mit Form (Einfügen, Bild) ---------------------------------

    /**
     * Ersetzt [von]..[bis] durch einen anderen Formtext: Sein erster Absatz
     * verschmilzt mit dem Text davor, sein letzter mit dem danach; ein leerer
     * Absatz davor nimmt die Form des ersten eingefügten an. Wie
     * `dokument_einfuegen` im Kern. Gibt die Stelle hinter dem Eingefügten zurück.
     */
    fun einsetzen(
        von: Int,
        bis: Int,
        teil: Formtext,
        zitatDazu: Boolean = true,
    ): Int {
        val (a, b) = geordnet(von, bis)
        // Erst löschen, wie getippt.
        abgleichen(text.substring(0, a) + text.substring(b))
        val zeile = zeileBei(a)
        // Steht vor der Stelle nichts in der Zeile, nimmt sie die Form des ersten Eingefügten an.
        val kopfLeer = a == zeilenanfaenge()[zeile]
        // Eingefügtes steht im Zitat, in das es kommt.
        val zitatHier = if (zitatDazu) bloecke[zeile].zitat else 0u
        val neueBloecke =
            teil.bloecke.map { it.copy(zitat = (it.zitat + zitatHier).coerceAtMost(ZITATEBENE_GRENZE)) }
        text = text.substring(0, a) + teil.text + text.substring(a)
        formen.addAll(a, teil.formen)
        // Ein einzelner Absatz bringt nur seine Zeichen; die Form der Zeile bleibt.
        // Sonst kommen die übrigen mit ihrer Form, und der letzte nimmt den
        // Rest der Zielzeile auf.
        if (neueBloecke.size > 1) {
            if (kopfLeer) bloecke[zeile] = neueBloecke[0]
            bloecke.addAll(zeile + 1, neueBloecke.subList(1, neueBloecke.size))
        }
        tippform = null
        return a + teil.text.length
    }

    /**
     * Teilt an der Auswahl: was davor steht und was danach. Die Auswahl
     * selbst fällt weg; der geteilte Absatz steht mit seiner Form in beiden.
     */
    fun teilen(
        von: Int,
        bis: Int,
    ): Pair<Formtext, Formtext> {
        val (a, b) = geordnet(von, bis)
        val oben = zeileBei(a)
        val unten = zeileBei(b)
        val kopf = Formtext(text.substring(0, a), formen.subList(0, a), bloecke.subList(0, oben + 1))
        val schwanz = Formtext(text.substring(b), formen.subList(b, text.length), bloecke.subList(unten, bloecke.size))
        return kopf to schwanz
    }

    /** Hängt [teil] an: sein erster Absatz setzt den letzten von hier fort. */
    fun anhaengenImAbsatz(teil: Formtext) {
        einsetzen(text.length, text.length, teil, zitatDazu = false)
    }

    /** Hängt [teil] als eigene Absätze an. */
    fun anhaengenAlsAbsaetze(teil: Formtext) {
        text = text + "\n" + teil.text
        formen += Zeichenform.SCHLICHT
        formen += teil.formen
        bloecke += teil.bloecke
        tippform = null
    }

    // --- Auszeichnung -------------------------------------------------------

    private fun textstellen(
        von: Int,
        bis: Int,
    ): List<Int> {
        val (a, b) = geordnet(von, bis)
        return (a until b).filter { text[it] != '\n' && formen[it].bild == null }
    }

    fun merkmalUeberall(
        von: Int,
        bis: Int,
        merkmal: Merkmal,
    ): Boolean {
        if (von == bis) return tippformBei(von).hat(merkmal)
        val stellen = textstellen(von, bis)
        return stellen.isNotEmpty() && stellen.all { formen[it].hat(merkmal) }
    }

    /** Sind alle schon so ausgezeichnet, weg damit — sonst überall an. Ohne Auswahl: für das Weitertippen. */
    fun merkmalUmschalten(
        von: Int,
        bis: Int,
        merkmal: Merkmal,
    ) {
        val wert = !merkmalUeberall(von, bis, merkmal)
        if (von == bis) {
            tippform = Tippform(von, tippformBei(von).mit(merkmal, wert))
            return
        }
        for (i in textstellen(von, bis)) formen[i] = formen[i].mit(merkmal, wert)
    }

    fun farbeSetzen(
        von: Int,
        bis: Int,
        farbe: String?,
    ) {
        if (von == bis) {
            tippform = Tippform(von, tippformBei(von).copy(farbe = farbe))
            return
        }
        for (i in textstellen(von, bis)) formen[i] = formen[i].copy(farbe = farbe)
    }

    /** Setzt (oder mit `null` entfernt) den Verweis im Bereich; Bilder bekommen ihn mit. */
    fun verweisSetzen(
        von: Int,
        bis: Int,
        ziel: String?,
    ) {
        val (a, b) = geordnet(von, bis)
        for (i in a until b) if (text[i] != '\n') formen[i] = formen[i].copy(verweis = ziel)
    }

    /** Der ganze Verweis, in dem [stelle] steht oder der direkt davor endet: Bereich und Ziel. */
    fun verweisBei(stelle: Int): Pair<IntRange, String>? {
        val ziel =
            formen.getOrNull(stelle)?.verweis?.takeIf { stelle < text.length && text[stelle] != '\n' }
                ?: formen.getOrNull(stelle - 1)?.verweis?.takeIf { stelle > 0 && text[stelle - 1] != '\n' }
                ?: return null
        var anfang = if (formen.getOrNull(stelle)?.verweis == ziel) stelle else stelle - 1
        while (anfang > 0 && text[anfang - 1] != '\n' && formen[anfang - 1].verweis == ziel) anfang--
        var ende = anfang
        while (ende < text.length && text[ende] != '\n' && formen[ende].verweis == ziel) ende++
        return (anfang until ende) to ziel
    }

    /** Fügt [anzeige] als Verweis auf [ziel] an [von]..[bis] ein (ersetzt die Auswahl). */
    fun verweisEinfuegen(
        von: Int,
        bis: Int,
        anzeige: String,
        ziel: String,
    ): Int {
        val (a, b) = geordnet(von, bis)
        val form = tippformBei(a).copy(verweis = ziel)
        val sauber = anzeige.replace('\n', ' ').replace(BILDZEICHEN, ' ')
        return einsetzen(a, b, Formtext(sauber, List(sauber.length) { form }))
    }

    /**
     * Nimmt im Bereich alle Auszeichnung weg — Verweise und Bilder bleiben.
     * Überschriften werden Absätze, Größe und Ausrichtung normal; Listen und
     * Zitate bleiben, sie sind Gliederung. Wie `formatierung_entfernen` im Kern.
     */
    fun formatierungEntfernen(
        von: Int,
        bis: Int,
    ) {
        for (i in textstellen(von, bis)) {
            formen[i] = Zeichenform(verweis = formen[i].verweis)
        }
        if (von == bis) tippform = Tippform(von, Zeichenform())
        for (z in zeilenBereich(von, bis)) {
            val block = bloecke[z]
            bloecke[z] =
                block.copy(
                    art = if (block.art is BlockKind.Heading) BlockKind.Paragraph else block.art,
                    groesse = FontSize.NORMAL,
                    ausrichtung = TextAlign.LEFT,
                )
        }
    }

    // --- Absätze ------------------------------------------------------------

    fun absatzform(
        von: Int,
        bis: Int,
    ): Absatzform? {
        val formen = zeilenBereich(von, bis).map { absatzformVon(bloecke[it].art) }.distinct()
        return formen.singleOrNull()
    }

    /** Eine Liste, die schon alle sind, wird wieder Absatz — derselbe Knopf schaltet an und aus. */
    fun absatzformSetzen(
        von: Int,
        bis: Int,
        form: Absatzform,
    ) {
        val schon = absatzform(von, bis) == form
        for (z in zeilenBereich(von, bis)) {
            val block = bloecke[z]
            val ebene = block.listenebene ?: 0u
            val art =
                when (form) {
                    Absatzform.Absatz -> BlockKind.Paragraph
                    is Absatzform.Ueberschrift -> BlockKind.Heading(form.stufe.coerceIn(1u, 3u))
                    Absatzform.Aufzaehlung -> if (schon) BlockKind.Paragraph else BlockKind.Bullet(ebene)
                    Absatzform.Nummeriert -> if (schon) BlockKind.Paragraph else BlockKind.Numbered(ebene)
                }
            bloecke[z] = block.copy(art = art)
        }
    }

    /** Rückt Listenpunkte ein (+1) oder aus (−1); auf Ebene 0 ausgerückt wird ein Absatz. */
    fun einruecken(
        von: Int,
        bis: Int,
        richtung: Int,
    ): Boolean {
        var geaendert = false
        for (z in zeilenBereich(von, bis)) {
            val block = bloecke[z]
            val art = block.art
            val ebene = block.listenebene ?: continue
            val neu =
                when {
                    richtung > 0 -> (ebene + 1u).coerceAtMost(LISTENEBENE_HOECHSTENS)
                    ebene == 0u -> null
                    else -> ebene - 1u
                }
            val neueArt =
                when {
                    neu == null -> BlockKind.Paragraph
                    art is BlockKind.Bullet -> BlockKind.Bullet(neu)
                    else -> BlockKind.Numbered(neu)
                }
            if (neueArt != art) {
                bloecke[z] = block.copy(art = neueArt)
                geaendert = true
            }
        }
        return geaendert
    }

    /** Sind alle zitiert, eine Ebene weniger, sonst eine mehr. */
    fun zitatUmschalten(
        von: Int,
        bis: Int,
    ) {
        val bereich = zeilenBereich(von, bis)
        val alle = bereich.all { bloecke[it].zitat > 0u }
        for (z in bereich) {
            val block = bloecke[z]
            val zitat = if (alle) block.zitat - 1u else (block.zitat + 1u).coerceAtMost(ZITATEBENE_HOECHSTENS)
            bloecke[z] = block.copy(zitat = zitat)
        }
    }

    fun groesseSetzen(
        von: Int,
        bis: Int,
        groesse: FontSize,
    ) {
        for (z in zeilenBereich(von, bis)) bloecke[z] = bloecke[z].copy(groesse = groesse)
    }

    fun ausrichtungSetzen(
        von: Int,
        bis: Int,
        ausrichtung: TextAlign,
    ) {
        for (z in zeilenBereich(von, bis)) bloecke[z] = bloecke[z].copy(ausrichtung = ausrichtung)
    }

    /** Die Nummer jedes Absatzes in einer nummerierten Liste (sonst `null`) — wie `nummern` im Kern. */
    fun nummern(): List<UInt?> {
        data class Zaehler(
            val zitat: UInt,
            val ebene: UInt,
            val nummeriert: Boolean,
            var zahl: UInt,
        )
        val zaehler = mutableListOf<Zaehler>()
        return bloecke.map { block ->
            val ebene = block.listenebene
            if (ebene == null) {
                zaehler.clear()
                null
            } else {
                val nummeriert = block.art is BlockKind.Numbered
                zaehler.retainAll { it.zitat == block.zitat && it.ebene <= ebene }
                val eintrag = zaehler.find { it.ebene == ebene }
                when {
                    eintrag == null -> {
                        zaehler.add(Zaehler(block.zitat, ebene, nummeriert, 1u))
                    }

                    eintrag.nummeriert == nummeriert -> {
                        eintrag.zahl++
                    }

                    else -> {
                        zaehler.remove(eintrag)
                        zaehler.add(Zaehler(block.zitat, ebene, nummeriert, 1u))
                    }
                }
                if (nummeriert) zaehler.first { it.ebene == ebene }.zahl else null
            }
        }
    }

    /** Ohne eigenen Inhalt: nur leere Absätze. */
    fun istLeer(): Boolean = text.all { it == '\n' }
}

private fun absatzformVon(art: BlockKind): Absatzform =
    when (art) {
        is BlockKind.Heading -> Absatzform.Ueberschrift(art.level)
        is BlockKind.Bullet -> Absatzform.Aufzaehlung
        is BlockKind.Numbered -> Absatzform.Nummeriert
        else -> Absatzform.Absatz
    }

private fun geordnet(
    a: Int,
    b: Int,
): Pair<Int, Int> = if (a <= b) a to b else b to a

/** Was zwischen zwei Fassungen eines Textes anders ist: ein Bereich, ersetzt durch einen anderen. */
internal data class Unterschied(
    val anfang: Int,
    val altesEnde: Int,
    val neuesEnde: Int,
) {
    companion object {
        fun von(
            alt: CharSequence,
            neu: CharSequence,
        ): Unterschied {
            val kuerzer = minOf(alt.length, neu.length)
            var anfang = 0
            while (anfang < kuerzer && alt[anfang] == neu[anfang]) anfang++
            var ende = 0
            while (ende < kuerzer - anfang && alt[alt.length - 1 - ende] == neu[neu.length - 1 - ende]) ende++
            return Unterschied(anfang, alt.length - ende, neu.length - ende)
        }
    }
}
