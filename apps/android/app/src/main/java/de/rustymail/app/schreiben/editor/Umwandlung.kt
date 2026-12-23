package de.rustymail.app.schreiben.editor

import de.rustymail.core.BlockKind
import de.rustymail.core.ComposeBlock
import de.rustymail.core.ComposeDocument
import de.rustymail.core.Run

/**
 * Das Schreibdokument als Teile für den Editor: aufeinanderfolgende
 * bearbeitbare Blöcke werden ein Text, jeder bewahrte Block ein eigener
 * Teil. Rein strukturell — kein HTML auf dem Gerät.
 */
fun teile(dokument: ComposeDocument): List<Teil> {
    val teile = mutableListOf<Teil>()
    val strecke = mutableListOf<ComposeBlock>()

    fun abschliessen() {
        if (strecke.isNotEmpty()) teile += Teil.Text(formtext(strecke))
        strecke.clear()
    }
    for (block in dokument.blocks) {
        if (block.kind is BlockKind.Preserved) {
            abschliessen()
            teile += Teil.Bewahrt(block)
        } else {
            strecke += block
        }
    }
    abschliessen()
    if (teile.isEmpty()) teile += Teil.Text(Formtext())
    return teile
}

/** Die Teile zurück als Schreibdokument — die Wahrheit, die gespeichert und gesendet wird. */
fun dokument(teile: List<Teil>): ComposeDocument =
    ComposeDocument(
        blocks =
            teile.flatMap { teil ->
                when (teil) {
                    is Teil.Text -> bloecke(teil.formtext)
                    is Teil.Bewahrt -> listOf(teil.block)
                }
            },
    )

/** Bearbeitbare Blöcke als ein Text: Absätze durch `\n`, Umbrüche im Absatz als [ZEILENUMBRUCH]. */
fun formtext(bloecke: List<ComposeBlock>): Formtext {
    if (bloecke.isEmpty()) return Formtext()
    val text = StringBuilder()
    val formen = ArrayList<Zeichenform>()
    bloecke.forEachIndexed { stelle, block ->
        if (stelle > 0) {
            text.append('\n')
            formen += Zeichenform.SCHLICHT
        }
        for (lauf in block.runs) {
            val form =
                Zeichenform(
                    fett = lauf.bold,
                    kursiv = lauf.italic,
                    unterstrichen = lauf.underline,
                    durchgestrichen = lauf.strikethrough,
                    farbe = lauf.color,
                    verweis = lauf.link,
                    bild = lauf.image,
                )
            val stueck = lauf.text.replace('\n', ZEILENUMBRUCH)
            text.append(stueck)
            repeat(stueck.length) { formen += form }
        }
    }
    return Formtext(
        text.toString(),
        formen,
        bloecke.map { Blockform(art = it.kind, zitat = it.quote, groesse = it.size, ausrichtung = it.align) },
    )
}

/** Der Text zurück als Blöcke: gleich ausgezeichnete Nachbarn ein Lauf, jedes Bild ein eigener. */
fun bloecke(formtext: Formtext): List<ComposeBlock> {
    val text = formtext.text
    val aus = ArrayList<ComposeBlock>(formtext.bloecke.size)
    var anfang = 0
    for (form in formtext.bloecke) {
        val ende = formtext.zeilenende(anfang)
        aus +=
            ComposeBlock(
                kind = form.art,
                quote = form.zitat,
                size = form.groesse,
                align = form.ausrichtung,
                runs = laeufe(text, formtext.formen, anfang, ende),
            )
        anfang = ende + 1
    }
    return aus
}

private fun laeufe(
    text: String,
    formen: List<Zeichenform>,
    anfang: Int,
    ende: Int,
): List<Run> {
    val laeufe = mutableListOf<Run>()
    var i = anfang
    while (i < ende) {
        val form = formen[i]
        var j = i + 1
        if (form.bild == null) {
            while (j < ende && formen[j] == form) j++
        }
        val stueck = text.substring(i, j).replace(ZEILENUMBRUCH, '\n')
        laeufe +=
            Run(
                text = stueck,
                bold = form.fett,
                italic = form.kursiv,
                underline = form.unterstrichen,
                strikethrough = form.durchgestrichen,
                color = form.farbe,
                link = form.verweis,
                image = form.bild,
            )
        i = j
    }
    return laeufe
}
