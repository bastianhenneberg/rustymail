package de.rustymail.app.aktualisierung

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * Die echte Release-Liste von GitHub (imkr, 18.12.2026, unverändert, zwei
 * Releases), umbenannt auf unsere Tags und unseren Dateinamen.
 */
fun antwort(
    neuestes: String = "android-v0.2.0",
    davor: String = "android-v0.1.0",
    apk: String = "rustymail-android.apk",
): String =
    echteAntwort()
        .replace("v0.21.210", neuestes)
        .replace("v0.21.209", davor)
        .replace("imkr-android.apk", apk)

fun echteAntwort(): String = checkNotNull(FassungTest::class.java.getResource("/github-releases.json")).readText()

@RunWith(RobolectricTestRunner::class)
class FassungTest {
    @Test
    fun liest_genau_drei_zahlen() {
        assertEquals(Fassung(0, 2, 0), Fassung.lesen("0.2.0"))
        assertEquals(Fassung(1, 20, 300), Fassung.lesen("1.20.300"))
        assertEquals("1.20.300", Fassung(1, 20, 300).toString())
    }

    @Test
    fun alles_andere_ist_keine_fassung() {
        val falsch =
            listOf(
                "",
                "1.2",
                "1.2.3.4",
                "v1.2.3",
                "android-v1.2.3",
                "1.2.3-beta",
                "1.2.3+4",
                " 1.2.3",
                "1.2.3\n",
                "01.2.3",
                "1.-2.3",
                "1.2.x",
                "1.2.9999999999",
                "611eac4",
                "2312345",
            )
        falsch.forEach { assertNull("„$it“", Fassung.lesen(it)) }
    }

    @Test
    fun vergleicht_nach_zahlen_und_nicht_nach_zeichen() {
        assertTrue(Fassung(0, 10, 0) > Fassung(0, 9, 9))
        assertTrue(Fassung(1, 0, 0) > Fassung(0, 99, 99))
        assertTrue(Fassung(0, 2, 10) > Fassung(0, 2, 9))
    }

    @Test
    fun das_apk_haengt_am_eigenen_release() {
        assertEquals(
            "https://github.com/bastianhenneberg/rustymail/releases/download/android-v0.2.0/rustymail-android.apk",
            Fassung(0, 2, 0).apk,
        )
    }

    @Test
    fun liest_die_neueste_fassung_aus_der_antwort_von_github() {
        assertEquals(Fassung(0, 2, 0), neuesteFassung(antwort()))
        assertEquals("höchste, nicht erste", Fassung(0, 3, 0), neuesteFassung(antwort(davor = "android-v0.3.0")))
    }

    @Test
    fun ein_neueres_desktop_release_verdeckt_das_der_app_nicht() {
        val antwort = antwort(neuestes = "desktop-v9.0.0", davor = "android-v0.2.0")
        assertEquals(Fassung(0, 2, 0), neuesteFassung(antwort))
    }

    @Test
    fun ein_release_ohne_fertiges_apk_zaehlt_nicht() {
        assertNull("fremde Releases", neuesteFassung(echteAntwort()))
        assertNull("Tag ohne android-v", neuesteFassung(antwort(neuestes = "9.0.0", davor = "v9.0.0")))
        assertNull("kein APK", neuesteFassung(antwort(apk = "rustymail-linux.tar.gz")))
        assertNull(
            "noch im Hochladen",
            neuesteFassung(antwort().ersetzt(""""state": ?"uploaded"""", """"state":"starter"""")),
        )
        assertNull("Entwurf", neuesteFassung(antwort().ersetzt("\"draft\": ?false", "\"draft\":true")))
        assertNull("Vorabversion", neuesteFassung(antwort().ersetzt("\"prerelease\": ?false", "\"prerelease\":true")))
    }

    @Test
    fun unlesbares_ist_kein_absturz() {
        listOf("", "<html>", "[]", "{}", "[1]", """[{"tag_name":"android-v0.2.0"}]""").forEach {
            assertNull("„$it“", neuesteFassung(it))
        }
    }

    /** Ersetzt jedes Vorkommen und fällt auf, wenn es keines gibt. */
    private fun String.ersetzt(
        muster: String,
        durch: String,
    ): String {
        val regex = Regex(muster)
        assertTrue(muster, regex.containsMatchIn(this))
        return replace(regex, durch)
    }
}
