package de.rustymail.app.ui

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.provider.OpenableColumns
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/**
 * Die Fotoauswahl liefert als Anzeigenamen eine Nummer („19“). Der Kern macht
 * aus dem Dateinamen den Alt-Text, und der steht beim Antworten im Zitat —
 * deshalb heisst ein Foto „Foto“ wie auf iOS (Bug #1873).
 */
@RunWith(RobolectricTestRunner::class)
class DateilesenTest {
    private val kontext = RuntimeEnvironment.getApplication()

    private fun gewaehlt(
        anzeigename: String,
        medientyp: String?,
    ): Uri {
        Fotoauswahl.anzeigename = anzeigename
        Fotoauswahl.medientyp = medientyp
        Robolectric.setupContentProvider(Fotoauswahl::class.java, AUTORITAET)
        val uri = Uri.parse("content://$AUTORITAET/picker/0/19")
        shadowOf(kontext.contentResolver).registerInputStream(uri, byteArrayOf(1, 2, 3).inputStream())
        return uri
    }

    @Test
    fun foto_aus_der_auswahl_heisst_foto_nicht_nummer() {
        val datei = fotoLesen(kontext, gewaehlt("19", "image/jpeg"))!!
        assertEquals("Foto.jpg", datei.dateiname)
        assertEquals(listOf<Byte>(1, 2, 3), datei.inhalt.toList())
    }

    @Test
    fun endung_folgt_dem_medientyp_sonst_dem_namen() {
        assertEquals("Foto.png", fotoLesen(kontext, gewaehlt("1000000019.png", "image/png"))!!.dateiname)
        assertEquals("Foto.gif", fotoLesen(kontext, gewaehlt("19", "image/gif"))!!.dateiname)
        assertEquals("Foto.webp", fotoLesen(kontext, gewaehlt("19.webp", null))!!.dateiname)
        assertEquals("Foto", fotoLesen(kontext, gewaehlt("19", null))!!.dateiname)
    }

    @Test
    fun eine_datei_behaelt_ihren_namen() {
        // Gegenprobe: Anhänge und „Bild aus Datei“ tragen den echten Namen weiter.
        assertEquals("Bericht.pdf", dateiLesen(kontext, gewaehlt("Bericht.pdf", "application/pdf"))!!.dateiname)
    }

    /** Wie der Medienanbieter hinter der Fotoauswahl: Name und Typ, sonst nichts. */
    class Fotoauswahl : ContentProvider() {
        override fun onCreate() = true

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor = MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf(anzeigename)) }

        override fun getType(uri: Uri) = medientyp

        override fun insert(
            uri: Uri,
            values: ContentValues?,
        ): Uri? = null

        override fun delete(
            uri: Uri,
            selection: String?,
            selectionArgs: Array<out String>?,
        ) = 0

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            selectionArgs: Array<out String>?,
        ) = 0

        companion object {
            var anzeigename = ""
            var medientyp: String? = null
        }
    }

    private companion object {
        const val AUTORITAET = "de.rustymail.test.fotos"
    }
}
