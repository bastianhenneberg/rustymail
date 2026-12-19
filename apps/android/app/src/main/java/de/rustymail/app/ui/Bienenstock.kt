// Erzeugt aus farben/bienenstock.json — nicht von Hand ändern.
// Neu: FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop kotlin_werte

package de.rustymail.app.ui

import androidx.compose.ui.graphics.Color

/** Die Farben des Farbschemas „Bienenstock“, hell oder dunkel. */
internal data class Bienenstock(
    /** Hintergrund der Listen und der Mail. */
    val grund: Color,
    /** Abgesetzte Flächen. */
    val flaeche: Color,
    /** Text. */
    val text: Color,
    /** Nebensächliches: Zeiten, Hinweise. */
    val gedaempft: Color,
    /** Trennlinien. */
    val linie: Color,
    /** Hauptknöpfe — nur als Fläche. */
    val honig: Color,
    /** Schrift auf Honig. */
    val aufHonig: Color,
    /** Akzent als Schrift oder Symbol. */
    val akzentschrift: Color,
    /** Punkt ungelesener Mails. */
    val ungelesen: Color,
    /** Gewählte Zeile. */
    val auswahl: Color,
    /** Verweise. */
    val verweis: Color,
    /** Fehler, als Schrift. */
    val fehler: Color,
    /** Stern, Schlummern, Warnung. */
    val warnung: Color,
    /** Erfolg, als Schrift. */
    val erfolg: Color,
    /** Markierter Text. */
    val markierung: Color,
    /** Schreibmarke. */
    val marke: Color,
    /** Zeile unter dem Finger. */
    val unterZeiger: Color,
) {
    companion object {
        val Hell =
            Bienenstock(
                grund = Color(0xFFFFFFFF),
                flaeche = Color(0xFFF3F1EC),
                text = Color(0xFF1E2127),
                gedaempft = Color(0xFF5C626C),
                linie = Color(0xFFE3DED2),
                honig = Color(0xFFFABE00),
                aufHonig = Color(0xFF000000),
                akzentschrift = Color(0xFF875F00),
                ungelesen = Color(0xFF875F00),
                auswahl = Color(0x33FABE00),
                verweis = Color(0xFF1D5FD6),
                fehler = Color(0xFFA81818),
                warnung = Color(0xFF9A4D0E),
                erfolg = Color(0xFF3F6B1F),
                markierung = Color(0x66FABE00),
                marke = Color(0xFF875F00),
                unterZeiger = Color(0xFFEFEBE1),
            )

        val Dunkel =
            Bienenstock(
                grund = Color(0xFF1E2127),
                flaeche = Color(0xFF282C34),
                text = Color(0xFFDCDFE4),
                gedaempft = Color(0xFF9AA1AC),
                linie = Color(0xFF3E4451),
                honig = Color(0xFFFABE00),
                aufHonig = Color(0xFF000000),
                akzentschrift = Color(0xFFFABE00),
                ungelesen = Color(0xFFFABE00),
                auswahl = Color(0x24FABE00),
                verweis = Color(0xFF61AFEF),
                fehler = Color(0xFFE88890),
                warnung = Color(0xFFE8914A),
                erfolg = Color(0xFF98C379),
                markierung = Color(0x40FABE00),
                marke = Color(0xFFFABE00),
                unterZeiger = Color(0xFF282C34),
            )
    }
}
