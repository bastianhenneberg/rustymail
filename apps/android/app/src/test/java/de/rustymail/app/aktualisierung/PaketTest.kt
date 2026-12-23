package de.rustymail.app.aktualisierung

import android.content.pm.PackageInstaller
import android.content.pm.Signature
import de.rustymail.app.XmlTexts
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PaketTest {
    private val eigenes = setOf(Signature("a9ce"))
    private val installiert = Paket("de.rustymail.app", 253, eigenes)
    private val neuere = installiert.copy(code = 254)

    @Test
    fun eine_neuere_fassung_mit_gleichem_zertifikat_geht_durch() =
        assertNull(ablehnung(XmlTexts.GERMAN, neuere, installiert))

    @Test
    fun ein_fremder_paketname_wird_abgelehnt() =
        assertEquals(
            "Die geladene Datei ist nicht RustyMail und wurde verworfen.",
            ablehnung(XmlTexts.GERMAN, neuere.copy(name = "de.rustymail.app.testserver"), installiert),
        )

    @Test
    fun gleiche_und_aeltere_fassungen_werden_abgelehnt() =
        listOf(253L, 252L, 0L).forEach {
            assertEquals(
                "Die geladene Datei ist nicht neuer als diese App.",
                ablehnung(XmlTexts.GERMAN, neuere.copy(code = it), installiert),
            )
        }

    @Test
    fun ein_anderes_zertifikat_wird_abgelehnt() =
        listOf(setOf(Signature("beef")), eigenes + Signature("beef"), emptySet()).forEach {
            assertEquals(
                "Die geladene Datei ist anders unterschrieben als diese App und wurde verworfen.",
                ablehnung(XmlTexts.GERMAN, neuere.copy(zertifikate = it), installiert),
            )
        }

    @Test
    fun ohne_lesbare_zertifikate_geht_nichts_durch() =
        assertEquals(
            "Die geladene Datei ist anders unterschrieben als diese App und wurde verworfen.",
            ablehnung(
                XmlTexts.GERMAN,
                neuere.copy(zertifikate = emptySet()),
                installiert.copy(zertifikate = emptySet()),
            ),
        )

    @Test
    fun eine_unlesbare_datei_wird_abgelehnt() =
        assertEquals(
            "Die geladene Datei ist keine lesbare App. Bitte noch einmal versuchen.",
            ablehnung(XmlTexts.GERMAN, null, installiert),
        )

    @Test
    fun ein_nein_ist_kein_fehler() {
        assertNull(installationsfehler(XmlTexts.GERMAN, PackageInstaller.STATUS_FAILURE_ABORTED))
        assertEquals(
            "Android hat die neue Version abgelehnt.",
            installationsfehler(XmlTexts.GERMAN, PackageInstaller.STATUS_FAILURE_CONFLICT),
        )
        assertEquals(
            "Für die neue Version ist zu wenig Speicher frei.",
            installationsfehler(XmlTexts.GERMAN, PackageInstaller.STATUS_FAILURE_STORAGE),
        )
    }
}
