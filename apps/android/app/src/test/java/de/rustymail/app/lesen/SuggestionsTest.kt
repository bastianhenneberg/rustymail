@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.nachricht
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AssistantException
import de.rustymail.core.AssistantSource
import de.rustymail.core.Body
import de.rustymail.core.CoreInterface
import de.rustymail.core.FolderSuggestion
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** The core here knows neither sending nor moving: either call would fail the test. */
class SuggestionsTest {
    @get:Rule val haupt = Hauptthread()

    private val ort = Gespraechsort("k1/INBOX", "t1")
    private var source: AssistantSource = AssistantSource.Ollama("http://100.97.10.160:11434", "qwen3:8b")
    private val reply = CompletableDeferred<String>()
    private var folder: () -> FolderSuggestion? = { FolderSuggestion("k1/Kunden/Müller", "Kunden / Müller") }
    private val opened = mutableListOf<Suggestion.Reply>()

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override fun assistantSetting() = source

            override fun assistantForgetState(
                folderId: String,
                threadId: String,
            ) = Unit

            override suspend fun assistantSuggestReply(
                folderId: String,
                threadId: String,
                hint: String?,
            ) = reply.await()

            override suspend fun assistantSuggestFolder(
                folderId: String,
                threadId: String,
            ) = folder()
        }

    private fun suggestions() =
        Suggestions(quelle(kern), CoroutineScope(haupt.dispatcher), XmlTexts.GERMAN, haupt.dispatcher) {
            "Kern: ${it.javaClass.simpleName}"
        }

    private fun Suggestions.shown() = state.value[ort] ?: ConversationSuggestions()

    @Test
    fun a_reply_opens_when_the_person_is_still_there() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.enter(ort) { "n1" }
            suggestions.suggestReply(ort, "n1", opened::add)
            testScheduler.advanceUntilIdle()
            assertEquals(
                Suggestion.Running(
                    "Ollama qwen3:8b schreibt einen Antwortvorschlag … Ist das Modell noch nicht geladen, " +
                        "lädt Ollama es zuerst; das kann eine Weile dauern.",
                ),
                suggestions.shown().reply,
            )
            reply.complete("Gern am [Datum].")
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(Suggestion.Reply("Gern am [Datum].", "von Ollama qwen3:8b", "n1")), opened)

            suggestions.closeReply(ort)
            assertNull(suggestions.shown().reply)
            val handover = ReplyHandover()
            handover.put(opened.single())
            assertNull("another message", handover.take("n2"))
            assertEquals(SuggestedReply("Gern am [Datum].", "von Ollama qwen3:8b"), handover.take("n1"))
            assertNull("only once", handover.take("n1"))
        }

    /** Whoever has gone elsewhere is not interrupted: the card waits. */
    @Test
    fun elsewhere_the_card_waits() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.enter(ort) { "n1" }
            suggestions.suggestReply(ort, "n1", opened::add)
            suggestions.leave(ort)
            reply.complete("Gern.")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<Suggestion.Reply>(), opened)
            assertEquals(Suggestion.Reply("Gern.", "von Ollama qwen3:8b", "n1"), suggestions.shown().reply)
            suggestions.openReply(ort, "n1", opened::add)
            assertEquals(1, opened.size)
        }

    /** A newer message came: the suggestion may answer the wrong one. */
    @Test
    fun a_newer_message_makes_it_outdated() =
        runTest(haupt.dispatcher) {
            val outdated =
                Suggestion.Trouble(
                    Summary.Failed(
                        "Inzwischen ist eine neue Nachricht im Gespräch. Bitte noch einmal vorschlagen lassen.",
                        toSettings = false,
                    ),
                )
            val suggestions = suggestions()
            suggestions.enter(ort) { "n2" }
            suggestions.suggestReply(ort, "n1", opened::add)
            reply.complete("Gern.")
            testScheduler.advanceUntilIdle()
            assertEquals(outdated, suggestions.shown().reply)

            suggestions.leave(ort)
            suggestions.suggestReply(ort, "n1", opened::add)
            testScheduler.advanceUntilIdle()
            suggestions.openReply(ort, "n2", opened::add)
            assertEquals(outdated, suggestions.shown().reply)
            assertEquals(emptyList<Suggestion.Reply>(), opened)
        }

    @Test
    fun closed_while_running_stays_closed() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.enter(ort) { "n1" }
            suggestions.suggestReply(ort, "n1", opened::add)
            testScheduler.advanceUntilIdle()
            suggestions.closeReply(ort)
            reply.complete("Gern.")
            testScheduler.advanceUntilIdle()
            assertNull(suggestions.shown().reply)
            assertEquals(emptyList<Suggestion.Reply>(), opened)
        }

    @Test
    fun a_folder_or_none_is_only_shown() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.suggestFolder(ort)
            testScheduler.advanceUntilIdle()
            assertEquals(
                Suggestion.Folder("k1/Kunden/Müller", "Kunden / Müller", "von Ollama qwen3:8b"),
                suggestions.shown().folder,
            )
            folder = { null }
            suggestions.suggestFolder(ort)
            testScheduler.advanceUntilIdle()
            assertEquals(Suggestion.NoFolder("von Ollama qwen3:8b"), suggestions.shown().folder)
            suggestions.closeFolder(ort)
            assertEquals(emptyMap<Gespraechsort, ConversationSuggestions>(), suggestions.state.value)
        }

    @Test
    fun without_consent_a_hint_and_without_a_source_nothing() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            folder = { throw AssistantException.NoConsent("k1") }
            suggestions.suggestFolder(ort)
            testScheduler.advanceUntilIdle()
            assertEquals(
                Suggestion.Trouble(
                    Summary.Hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt."),
                ),
                suggestions.shown().folder,
            )
            source = AssistantSource.Off
            suggestions.suggestFolder(ort)
            testScheduler.advanceUntilIdle()
            assertNull(suggestions.shown().folder)
        }

    @Test
    fun the_last_message_from_somebody_else_is_answered() {
        val theirs = nachricht("n1", Body.Text("Passt es?"))
        val mine = nachricht("n2", Body.Text("Ja")).copy(fromMe = true)
        assertEquals("n1", messageToAnswer(listOf(theirs, mine))?.id)
        assertNull(messageToAnswer(listOf(mine)))
    }
}
