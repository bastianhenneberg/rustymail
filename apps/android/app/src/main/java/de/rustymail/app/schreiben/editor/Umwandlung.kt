package de.rustymail.app.schreiben.editor

import de.rustymail.kern.Blockart
import de.rustymail.kern.Lauf
import de.rustymail.kern.Schreibblock
import de.rustymail.kern.Schreibdokument

/**
 * Das Schreibdokument als Teile für den Editor: aufeinanderfolgende
 * bearbeitbare Blöcke werden ein Text, jeder bewahrte Block ein eigener
 * Teil. Rein strukturell — kein HTML auf dem Gerät.
 */
fun teile(dokument: Schreibdokument): List<Teil> {
    val teile = mutableListOf<Teil>()
    val strecke = mutableListOf<Schreibblock>()

    fun abschliessen() {
        if (strecke.isNotEmpty()) teile += Teil.Text(formtext(strecke))
        strecke.clear()
    }
    for (block in dokument.bloecke) {
        if (block.art is Blockart.Bewahrt) {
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
fun dokument(teile: List<Teil>): Schreibdokument =
    Schreibdokument(
        bloecke =
            teile.flatMap { teil ->
                when (teil) {
                    is Teil.Text -> bloecke(teil.formtext)
                    is Teil.Bewahrt -> listOf(teil.block)
                }
            },
    )

/** Bearbeitbare Blöcke als ein Text: Absätze durch `\n`, Umbrüche im Absatz als [ZEILENUMBRUCH]. */
fun formtext(bloecke: List<Schreibblock>): Formtext {
    if (bloecke.isEmpty()) return Formtext()
    val text = StringBuilder()
    val formen = ArrayList<Zeichenform>()
    bloecke.forEachIndexed { stelle, block ->
        if (stelle > 0) {
            text.append('\n')
            formen += Zeichenform.SCHLICHT
        }
        for (lauf in block.laeufe) {
            val form =
                Zeichenform(
                    fett = lauf.fett,
                    kursiv = lauf.kursiv,
                    unterstrichen = lauf.unterstrichen,
                    durchgestrichen = lauf.durchgestrichen,
                    farbe = lauf.farbe,
                    verweis = lauf.verweis,
                    bild = lauf.bild,
                )
            val stueck = lauf.text.replace('\n', ZEILENUMBRUCH)
            text.append(stueck)
            repeat(stueck.length) { formen += form }
        }
    }
    return Formtext(
        text.toString(),
        formen,
        bloecke.map { Blockform(art = it.art, zitat = it.zitat, groesse = it.groesse, ausrichtung = it.ausrichtung) },
    )
}

/** Der Text zurück als Blöcke: gleich ausgezeichnete Nachbarn ein Lauf, jedes Bild ein eigener. */
fun bloecke(formtext: Formtext): List<Schreibblock> {
    val text = formtext.text
    val aus = ArrayList<Schreibblock>(formtext.bloecke.size)
    var anfang = 0
    for (form in formtext.bloecke) {
        val ende = formtext.zeilenende(anfang)
        aus +=
            Schreibblock(
                art = form.art,
                zitat = form.zitat,
                groesse = form.groesse,
                ausrichtung = form.ausrichtung,
                laeufe = laeufe(text, formtext.formen, anfang, ende),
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
): List<Lauf> {
    val laeufe = mutableListOf<Lauf>()
    var i = anfang
    while (i < ende) {
        val form = formen[i]
        var j = i + 1
        if (form.bild == null) {
            while (j < ende && formen[j] == form) j++
        }
        val stueck = text.substring(i, j).replace(ZEILENUMBRUCH, '\n')
        laeufe +=
            Lauf(
                text = stueck,
                fett = form.fett,
                kursiv = form.kursiv,
                unterstrichen = form.unterstrichen,
                durchgestrichen = form.durchgestrichen,
                farbe = form.farbe,
                verweis = form.verweis,
                bild = form.bild,
            )
        i = j
    }
    return laeufe
}
