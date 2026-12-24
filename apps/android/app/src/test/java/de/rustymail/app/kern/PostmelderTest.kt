@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.kern

import de.rustymail.app.XmlTexts
import de.rustymail.core.Event
import de.rustymail.core.NewMessage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class PostmelderTest {
    @get:Rule val ordner = TemporaryFolder()

    private class Schirm : Anzeige {
        override var erlaubt = true
        val gezeigt = mutableListOf<Triple<Gemeldet, String, String>>()
        var weggenommen = 0

        override fun zeigen(
            gemeldet: Gemeldet,
            ueberschrift: String,
            text: String,
        ) {
            gezeigt += Triple(gemeldet, ueberschrift, text)
        }

        override fun wegnehmen() {
            weggenommen++
        }
    }

    private val schirm = Schirm()
    private var vorn = false
    private var konten = mapOf("k1" to "Privat")
    private val einstellung by lazy { Benachrichtigungen(File(ordner.root, "benachrichtigungen")) }
    private val melder by lazy {
        Postmelder(XmlTexts.GERMAN, einstellung, schirm, { vorn }) { id -> konten.takeIf { it.size > 1 }?.get(id) }
    }

    private fun neu(
        id: String,
        von: String = "kunde@beispiel.example",
        betreff: String = "Angebot $id",
    ) = NewMessage(id, "t-$id", von, betreff, 1_000)

    private fun post(
        vararg nachrichten: NewMessage,
        konto: String = "k1",
    ) = Event.NewMail(konto, "$konto/INBOX", nachrichten.toList())

    @Test
    fun eine_neue_nachricht_hinten_meldet_absender_und_betreff_und_zielt_aufs_gespraech() =
        runTest {
            melder.melden(post(neu("a")))
            val (gemeldet, ueberschrift, text) = schirm.gezeigt.single()
            assertEquals("kunde@beispiel.example", ueberschrift)
            assertEquals("Angebot a", text)
            assertEquals(Postziel("k1", "k1/INBOX", "t-a", "Angebot a"), gemeldet.ziel)
        }

    @Test
    fun vorn_wird_nichts_gemeldet() =
        runTest {
            vorn = true
            melder.melden(post(neu("a")))
            assertTrue(schirm.gezeigt.isEmpty())
            // Gegenprobe: dieselbe Post hinten meldet sich.
            vorn = false
            melder.melden(post(neu("a")))
            assertEquals(1, schirm.gezeigt.size)
        }

    @Test
    fun ausgeschaltet_oder_ohne_erlaubnis_wird_nichts_gemeldet() =
        runTest {
            einstellung.setzen(false)
            melder.melden(post(neu("a")))
            assertTrue(schirm.gezeigt.isEmpty())
            assertFalse(melder.wach)

            einstellung.setzen(true)
            schirm.erlaubt = false
            melder.melden(post(neu("a")))
            assertTrue(schirm.gezeigt.isEmpty())
            assertFalse(melder.wach)

            schirm.erlaubt = true
            assertTrue(melder.wach)
            melder.melden(post(neu("a")))
            assertEquals(1, schirm.gezeigt.size)
        }

    @Test
    fun ungesehenes_sammelt_sich_je_konto_bis_die_app_vorn_war() =
        runTest {
            melder.melden(post(neu("a")))
            melder.melden(post(neu("b"), neu("a")))
            val (gemeldet, ueberschrift, _) = schirm.gezeigt.last()
            assertEquals("2 neue Nachrichten", ueberschrift)
            assertEquals(listOf("a", "b"), gemeldet.nachrichten.map { it.localId })
            assertEquals(Postziel("k1", "k1/INBOX"), gemeldet.ziel)

            melder.gesehen()
            assertEquals(1, schirm.weggenommen)
            melder.melden(post(neu("c")))
            assertEquals("kunde@beispiel.example", schirm.gezeigt.last().second)
        }

    @Test
    fun mehrere_konten_melden_getrennt_und_mit_namen() =
        runTest {
            konten = mapOf("k1" to "Privat", "k2" to "Arbeit")
            melder.melden(post(neu("a")))
            melder.melden(post(neu("b"), konto = "k2"))
            assertEquals(listOf("k1", "k2"), schirm.gezeigt.map { it.first.kontoId })
            assertEquals("kunde@beispiel.example · Arbeit", schirm.gezeigt.last().second)
            val (zweites, _, _) = schirm.gezeigt.last()
            assertEquals(1, zweites.nachrichten.size)
        }

    @Test
    fun hoert_nur_auf_neue_post() =
        runTest {
            val fluss = MutableSharedFlow<Event>()
            melder.hoeren(fluss, backgroundScope)
            runCurrent()
            fluss.emit(Event.SyncFinished("k1", "k1/INBOX", 1u, true))
            fluss.emit(post(neu("a")))
            runCurrent()
            assertEquals(1, schirm.gezeigt.size)
        }

    @Test
    fun sammelmeldung_nennt_drei_und_zaehlt_den_rest() {
        val (ueberschrift, text) =
            Postmelder.meldung(
                XmlTexts.GERMAN,
                null,
                listOf(neu("a"), neu("b", betreff = " "), neu("c"), neu("d"), neu("e")),
            )
        assertEquals("5 neue Nachrichten", ueberschrift)
        assertEquals(
            """
            kunde@beispiel.example: Angebot a
            kunde@beispiel.example: (kein Betreff)
            kunde@beispiel.example: Angebot c
            … und 2 weitere
            """.trimIndent(),
            text,
        )
        assertEquals("x@y · Privat", Postmelder.meldung(XmlTexts.GERMAN, "Privat", listOf(neu("a", von = "x@y"))).first)
    }

    @Test
    fun english_collected_notification() {
        val (ueberschrift, text) =
            Postmelder.meldung(XmlTexts.ENGLISH, null, listOf(neu("a"), neu("b", betreff = " "), neu("c"), neu("d")))
        assertEquals("4 new messages", ueberschrift)
        assertEquals("kunde@beispiel.example: (no subject)", text.lines()[1])
        assertEquals("… and 1 more", text.lines().last())
    }

    /** A push job may only end once the notification is up. */
    @Test
    fun settle_waits_for_a_notification_in_the_making() =
        runTest {
            val name = CompletableDeferred<String?>()
            val slow = Postmelder(XmlTexts.GERMAN, einstellung, schirm, { vorn }) { name.await() }
            launch { slow.melden(post(neu("a"))) }
            var settled = false
            launch {
                slow.settle()
                settled = true
            }
            runCurrent()
            assertFalse(settled)
            name.complete(null)
            runCurrent()
            assertTrue(settled)
            assertEquals(1, schirm.gezeigt.size)
        }
}
