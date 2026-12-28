@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.nachricht
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.Body
import de.rustymail.core.CoreInterface
import de.rustymail.core.Event
import de.rustymail.core.FolderRole
import de.rustymail.core.MessageInfo
import de.rustymail.core.RemoteContentPermission.ALLOWED
import de.rustymail.core.RemoteContentPermission.NOT_ALLOWED
import de.rustymail.core.RemoteContentState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

class GespraechViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val ereignisse = MutableSharedFlow<Event>(extraBufferCapacity = 8)
    private val abgeglichen = mutableListOf<String>()
    private val gelesen = mutableListOf<List<String>>()
    private var geholt = 0

    private fun mail(
        id: String,
        am: Long,
        ungelesen: Boolean = false,
    ) = nachricht(id, Body.Text("Text $id")).copy(unread = ungelesen, sentAt = am)

    private var bestand = listOf(mail("1", 10), mail("3", 30, ungelesen = true))

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun thread(
                folderId: String,
                threadId: String,
            ): List<MessageInfo> {
                geholt++
                return bestand
            }

            override suspend fun folders(accountId: String) =
                listOf(ordner("INBOX", FolderRole.INBOX), ordner("Junk", FolderRole.SPAM))

            override suspend fun remoteContentState(localIds: List<String>) =
                localIds.map { RemoteContentState(it, "lena@localhost", if (it == "1") ALLOWED else NOT_ALLOWED) }

            override suspend fun setSeen(
                folderId: String,
                threadId: String,
                read: Boolean,
            ) = Unit

            override suspend fun setMessagesSeen(
                folderId: String,
                threadId: String,
                localIds: List<String>,
                read: Boolean,
            ) {
                this@GespraechViewModelTest.gelesen += localIds
            }

            override suspend fun syncSent(accountId: String): Boolean {
                abgeglichen += accountId
                return true
            }
        }

    private fun gespraech(folderId: String = "k1/INBOX") =
        GespraechViewModel(
            quelle(kern),
            Gespraechsort(folderId, "t1"),
            ereignisse,
            falter = { emptyMap() },
            texts = XmlTexts.GERMAN,
            folderForRole = { all, role -> all.firstOrNull { it.role == role } },
        )

    /** Known without anybody asking to move, and not for a mail that is spam already (#12070). */
    @Test
    fun the_spam_folder_is_there_except_in_itself() =
        runTest(haupt.dispatcher) {
            val inInbox = gespraech()
            val inSpam = gespraech("k1/Junk")
            testScheduler.advanceUntilIdle()
            assertEquals(
                "k1/Junk",
                inInbox.zustand.value.spamFolder
                    ?.id,
            )
            assertNull(inSpam.zustand.value.spamFolder)
        }

    private fun fertig(
        ordnerId: String,
        geaendert: Boolean,
        kontoId: String = "k1",
    ) = Event.SyncFinished(kontoId, ordnerId, 0u, geaendert)

    @Test
    fun eine_eigene_antwort_aus_gesendet_kommt_dazu_ohne_etwas_zuzuklappen() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(setOf("3"), gespraech.zustand.value.stapel.offen)
            assertFalse(
                gespraech.zustand.value.nachrichten
                    .any { it.unread },
            )

            bestand = listOf(mail("1", 10), mail("2", 20), mail("3", 30), mail("4", 40))
            ereignisse.emit(fertig("k1/Sent", geaendert = true))
            testScheduler.advanceUntilIdle()
            val stand = gespraech.zustand.value
            assertEquals(listOf("1", "2", "3", "4"), stand.nachrichten.map { it.id })
            assertEquals(setOf("3"), stand.stapel.offen)
        }

    @Test
    fun bilder_freigegebener_absender_laden_ohne_antippen() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(setOf("1"), gespraech.bilder.erlaubt.value)
        }

    /** Jeder Ordner einmal auch ohne Änderung, danach nur noch, wenn sich etwas tat. */
    @Test
    fun nur_was_das_gespraech_betreffen_kann_liest_neu() =
        runTest(haupt.dispatcher) {
            gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(1, geholt)
            ereignisse.emit(fertig("k2/Sent", geaendert = true, kontoId = "k2"))
            testScheduler.advanceUntilIdle()
            assertEquals(1, geholt)
            repeat(3) { ereignisse.emit(fertig("k1/Sent", geaendert = false)) }
            testScheduler.advanceUntilIdle()
            assertEquals(2, geholt)
            ereignisse.emit(fertig("k1/Sent", geaendert = true))
            testScheduler.advanceUntilIdle()
            assertEquals(3, geholt)
        }

    @Test
    fun neue_post_gilt_erst_als_gelesen_wenn_sie_aufgeklappt_wird() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            bestand = bestand.map { it.copy(unread = false) } + mail("5", 50, ungelesen = true)
            ereignisse.emit(fertig("k1/INBOX", geaendert = true))
            testScheduler.advanceUntilIdle()
            gespraech.lesestand.umklappen { it.nachrichtUmklappen("1") }
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<List<String>>(), gelesen)
            gespraech.lesestand.umklappen { it.nachrichtUmklappen("5") }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(listOf("5")), gelesen)
            assertFalse(
                gespraech.zustand.value.nachrichten
                    .any { it.unread },
            )
        }

    @Test
    fun zurueck_aus_der_schreibmaske_wird_gesendet_geholt() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            gespraech.lesestand.eigeneHolen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), abgeglichen)
        }
}
