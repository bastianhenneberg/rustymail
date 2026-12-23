package de.rustymail.app.aktualisierung

import de.rustymail.app.XmlTexts
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.UnknownHostException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors

class ApkLadenTest {
    @get:Rule val ablage = TemporaryFolder()

    private val io = Executors.newCachedThreadPool().asCoroutineDispatcher()
    private val inhalt = ByteArray(300_000) { it.toByte() }
    private var reserviert: (Long) -> Unit = {}
    private val gefragt = mutableListOf<String>()
    private val antworten = mutableMapOf<String, Antwort>()
    private val ordner by lazy { File(ablage.root, "aktualisierung") }
    private val laden by lazy {
        ApkLaden(ordner, io, { _, bytes -> reserviert(bytes) }, XmlTexts.GERMAN) { adresse ->
            gefragt += adresse.toString()
            antworten[adresse.toString()] ?: throw UnknownHostException(adresse.host)
        }
    }

    private class Antwort(
        private val code: Int,
        private val ort: String? = null,
        private val laenge: Long = 0,
        private val koerper: InputStream = ByteArrayInputStream(ByteArray(0)),
    ) : HttpURLConnection(URL("https://github.com/")) {
        val getrennt = CountDownLatch(1)

        override fun getResponseCode() = code

        override fun getHeaderField(name: String) = ort.takeIf { name == "Location" }

        override fun getContentLengthLong() = laenge

        override fun getInputStream() = koerper

        override fun connect() = Unit

        override fun usingProxy() = false

        override fun disconnect() = getrennt.countDown()
    }

    private fun datei(
        laenge: Long = inhalt.size.toLong(),
        koerper: InputStream = ByteArrayInputStream(inhalt),
    ) = Antwort(200, laenge = laenge, koerper = koerper)

    private fun fehler(): String =
        assertThrows(Aktualisierungsfehler::class.java) {
            runBlocking { laden.laden(START) {} }
        }.message

    private fun nichtsLiegtHerum() = assertEquals(emptyList<File>(), ordner.listFiles().orEmpty().toList())

    @After fun aufraeumen() = io.close()

    @Test
    fun laedt_ueber_die_weiterleitung_von_github_und_meldet_den_stand() {
        antworten[START] = Antwort(302, ort = ZIEL)
        antworten[ZIEL] = datei()
        val stand = mutableListOf<Int>()
        val apk = runBlocking { laden.laden(START) { stand += it } }
        assertArrayEquals(inhalt, apk.readBytes())
        assertEquals(listOf(START, ZIEL), gefragt)
        assertEquals(100, stand.last())
        assertEquals(stand.sorted(), stand)
    }

    @Test
    fun verlaesst_github_nicht() {
        listOf(
            "https://evil.example/x.apk",
            "http://github.com/x.apk",
            "https://github.com.evil.example/x.apk",
            "https://github.com@evil.example/x.apk",
        ).forEach { fremd ->
            gefragt.clear()
            antworten[START] = Antwort(302, ort = fremd)
            antworten[fremd] = datei()
            assertEquals(fremd, "Der Download führt nicht zu GitHub und wurde nicht geladen.", fehler())
            assertEquals(listOf(START), gefragt)
            nichtsLiegtHerum()
        }
    }

    @Test
    fun laeuft_nicht_im_kreis() {
        antworten[START] = Antwort(302, ort = START)
        assertEquals("Der Download führt nicht zu GitHub und wurde nicht geladen.", fehler())
        assertEquals(4, gefragt.size)
    }

    @Test
    fun eine_absage_des_servers_nennt_ihre_nummer() {
        antworten[START] = Antwort(404)
        assertEquals("GitHub liefert die Datei gerade nicht (Fehler 404).", fehler())
        nichtsLiegtHerum()
    }

    @Test
    fun ohne_netz_eine_meldung() {
        assertEquals(ABGEBROCHEN, fehler())
        nichtsLiegtHerum()
    }

    @Test
    fun ein_zu_kurzer_download_ist_keiner() {
        antworten[START] = datei(laenge = inhalt.size + 1L)
        assertEquals(ABGEBROCHEN, fehler())
        nichtsLiegtHerum()
    }

    @Test
    fun reisst_die_verbindung_bleibt_nichts_liegen() {
        val reisst =
            object : InputStream() {
                private var gegeben = false

                override fun read(): Int = throw IOException("weg")

                override fun read(
                    ziel: ByteArray,
                    ab: Int,
                    laenge: Int,
                ): Int {
                    if (gegeben) throw IOException("weg")
                    gegeben = true
                    return laenge
                }
            }
        antworten[START] = datei(koerper = reisst)
        assertEquals(ABGEBROCHEN, fehler())
        nichtsLiegtHerum()
    }

    @Test
    fun ohne_platz_wird_nichts_geladen() {
        val verlangt = mutableListOf<Long>()
        reserviert = {
            verlangt += it
            throw IOException("voll")
        }
        antworten[START] = datei()
        assertEquals("Für die neue Version ist zu wenig Speicher frei.", fehler())
        assertEquals(listOf(inhalt.size.toLong()), verlangt)
        nichtsLiegtHerum()
    }

    @Test(timeout = 10_000)
    fun abbrechen_trennt_auch_eine_haengende_verbindung() =
        runBlocking {
            val liest = CountDownLatch(1)
            lateinit var antwort: Antwort
            val haengt =
                object : InputStream() {
                    override fun read(): Int {
                        liest.countDown()
                        antwort.getrennt.await()
                        throw IOException("getrennt")
                    }
                }
            antwort = datei(koerper = haengt)
            antworten[START] = antwort
            var fehler: Throwable? = null
            val lauf =
                launch(io) {
                    try {
                        laden.laden(START) {}
                    } catch (e: Aktualisierungsfehler) {
                        fehler = e
                    }
                }
            liest.await()
            lauf.cancelAndJoin()
            assertEquals("Abbrechen ist kein Fehler", null, fehler)
            nichtsLiegtHerum()
        }

    @Test
    fun raeumt_reste_frueherer_laeufe_weg() {
        val rest = File(ordner, "alt.apk")
        ordner.mkdirs()
        rest.writeText("halb")
        antworten[START] = datei()
        val apk = runBlocking { laden.laden(START) {} }
        assertFalse(rest.exists())
        assertTrue(apk.exists())
    }

    private companion object {
        const val START = "https://github.com/bastianhenneberg/rustymail/releases/download/x/rustymail-android.apk"
        const val ZIEL = "https://release-assets.githubusercontent.com/datei?sig=1"
        const val ABGEBROCHEN = "Der Download ist abgebrochen. Er braucht Internet, und RustyMail muss offen bleiben."
    }
}
