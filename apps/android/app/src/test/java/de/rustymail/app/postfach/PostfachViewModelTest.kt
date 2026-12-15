@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.kern.Ereignis
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.ThreadSeite
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test

class PostfachViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val ereignisse = MutableSharedFlow<Ereignis>(extraBufferCapacity = 8)
    private val gezeigt = mutableListOf<Pair<String, String?>>()
    private val abgeglichen = mutableListOf<String>()
    private var eingang = listOf(zeile("a", am = 2_000), zeile("b", am = 1_000))

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun konten() = listOf(konto("k1"))

            override suspend fun ordner(kontoId: String) =
                listOf(
                    ordner("Sent", Ordnerrolle.GESENDET),
                    ordner("Zeug", Ordnerrolle.SONSTIGER),
                    ordner("INBOX", Ordnerrolle.EINGANG, ungelesen = 1u),
                    ordner("Drafts", Ordnerrolle.ENTWUERFE),
                )

            override suspend fun threads(
                ordnerId: String,
                marke: String?,
                anzahl: UInt,
            ) = ThreadSeite(if (ordnerId == "k1/INBOX") eingang else emptyList(), null)

            override suspend fun abgleichen(ordnerId: String) {
                abgeglichen += ordnerId
            }

            override suspend fun vorladen(
                ordnerId: String,
                anzahl: UInt,
            ) = 0u

            override suspend fun ungelesenZaehlen(kontoId: String) = mapOf("k1/INBOX" to 3u)
        }

    private fun postfach() = PostfachViewModel(quelle(kern), ereignisse) { konto, ordner -> gezeigt += konto to ordner }

    @Test
    fun beginnt_im_eingang_mit_den_systemordnern_vorn() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertEquals(listOf("INBOX", "Drafts", "Sent", "Zeug"), stand.ordner.map { it.pfad })
            assertEquals("k1/INBOX", stand.ordnerId)
            assertEquals(listOf("a", "b"), stand.zeilen.map { it.threadId })
            assertEquals(listOf("k1/INBOX"), abgeglichen)
            assertEquals(listOf("k1" to "k1/INBOX"), gezeigt)
            // Nach dem Abgleich zählt der eigene Bestand.
            assertEquals(3u, stand.ordner.first().ungelesen)
            assertFalse(stand.laedt)
            assertFalse(stand.gleichtAb)
        }

    @Test
    fun neue_post_aus_dem_abgleich_erscheint_ohne_zutun() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            eingang = listOf(zeile("neu", am = 3_000, ungelesen = true)) + eingang
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("neu", "a", "b"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
        }

    @Test
    fun weggefallene_zeilen_verschwinden_und_geaenderte_werden_getauscht() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Ereignis.ZeilenWeg("k1/INBOX", listOf("b")))
            ereignisse.emit(Ereignis.ZeilenGeaendert("k1/INBOX", listOf(zeile("a", betreff = "Gelesen", am = 2_000))))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("Gelesen"),
                postfach.zustand.value.zeilen
                    .map { it.betreff },
            )
        }

    @Test
    fun eine_stoerung_im_hintergrund_wird_einmal_gemeldet() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Ereignis.Stoerung("Server schweigt"))
            testScheduler.advanceUntilIdle()
            assertEquals("Server schweigt", postfach.zustand.value.meldung)
            postfach.meldungGezeigt()
            assertEquals(null, postfach.zustand.value.meldung)
        }
}
