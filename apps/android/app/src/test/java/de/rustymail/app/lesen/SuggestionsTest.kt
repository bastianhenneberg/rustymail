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
import org.junit.Assert.assertTrue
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
    private val askedFor = mutableListOf<String>()
    private val revisions = mutableListOf<List<String>>()
    private var revision: suspend () -> String = { error("not asked for") }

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
                messageId: String,
                hint: String?,
            ): String {
                askedFor += messageId
                return reply.await()
            }

            override suspend fun assistantReviseReply(
                folderId: String,
                threadId: String,
                messageId: String,
                draft: String,
                instructions: List<String>,
            ): String {
                revisions += listOf(messageId, draft) + instructions
                return revision()
            }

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

    /** As on the desktop: the card shows it, and only the tap opens it. */
    @Test
    fun a_reply_waits_in_the_card_until_it_is_opened() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.suggestReply(ort, "n1")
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
            assertEquals(Suggestion.Reply("Gern am [Datum].", ORIGIN, "n1"), suggestions.shown().reply)
            suggestions.openReply(ort, opened::add)
            assertEquals(listOf(Suggestion.Reply("Gern am [Datum].", ORIGIN, "n1")), opened)

            suggestions.closeReply(ort)
            assertNull(suggestions.shown().reply)
            val handover = ReplyHandover()
            handover.put(opened.single())
            assertNull("another message", handover.take("n2"))
            assertEquals(SuggestedReply("Gern am [Datum].", ORIGIN), handover.take("n1"))
            assertNull("only once", handover.take("n1"))
        }

    /** Every round sends the text so far and all instructions, the new one last. */
    @Test
    fun a_revision_builds_on_the_ones_before() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            reply.complete("Gern.")
            suggestions.suggestReply(ort, "n1")
            testScheduler.advanceUntilIdle()
            suggestions.reviseReply(ort, "  ")
            testScheduler.advanceUntilIdle()
            assertEquals("nothing said, nothing asked", emptyList<List<String>>(), revisions)

            revision = { "Montag, Dienstag?" }
            suggestions.reviseReply(ort, " fünf Termine ")
            testScheduler.advanceUntilIdle()
            revision = { "Montag?" }
            suggestions.reviseReply(ort, "kürzer")
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf(
                    listOf("n1", "Gern.", "fünf Termine"),
                    listOf("n1", "Montag, Dienstag?", "fünf Termine", "kürzer"),
                ),
                revisions,
            )
            assertEquals(
                Suggestion.Reply("Montag?", ORIGIN, "n1", listOf("fünf Termine", "kürzer")),
                suggestions.shown().reply,
            )
        }

    @Test
    fun while_revising_the_old_text_stays_and_nothing_opens() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            reply.complete("Gern.")
            suggestions.suggestReply(ort, "n1")
            testScheduler.advanceUntilIdle()
            val answer = CompletableDeferred<String>()
            revision = answer::await
            suggestions.reviseReply(ort, "kürzer")
            testScheduler.advanceUntilIdle()
            val running = suggestions.shown().reply as Suggestion.Reply
            assertEquals("Gern.", running.text)
            assertTrue(running.revising.orEmpty().startsWith("Ollama qwen3:8b überarbeitet den Vorschlag …"))
            suggestions.reviseReply(ort, "länger")
            suggestions.openReply(ort, opened::add)
            testScheduler.advanceUntilIdle()
            assertEquals("one at a time", 1, revisions.size)
            assertEquals(emptyList<Suggestion.Reply>(), opened)
            suggestions.closeReply(ort)
            answer.complete("Ja.")
            testScheduler.advanceUntilIdle()
            assertNull("closed stays closed", suggestions.shown().reply)
        }

    @Test
    fun a_failed_revision_keeps_the_reply_and_says_why() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            reply.complete("Gern.")
            suggestions.suggestReply(ort, "n1")
            testScheduler.advanceUntilIdle()
            revision = { throw AssistantException.TooLong(70_000u, 60_000u) }
            suggestions.reviseReply(ort, "kürzer")
            testScheduler.advanceUntilIdle()
            val failed = suggestions.shown().reply as Suggestion.Reply
            assertEquals(Suggestion.Reply("Gern.", ORIGIN, "n1"), failed.copy(problem = null))
            val problem = failed.problem as Summary.Failed
            assertTrue(problem.text, problem.text.startsWith("Gespräch, Entwurf und Anweisungen sind zusammen zu lang"))

            source = AssistantSource.Off
            suggestions.reviseReply(ort, "kürzer")
            testScheduler.advanceUntilIdle()
            val off = suggestions.shown().reply as Suggestion.Reply
            assertEquals(Summary.Failed("Kern: Off", toSettings = true), off.problem)
        }

    /** The core is asked for exactly the open message; an earlier one keeps its reply. */
    @Test
    fun the_reply_answers_the_message_asked_for() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.suggestReply(ort, "n1")
            reply.complete("Gern.")
            testScheduler.advanceUntilIdle()
            suggestions.suggestReply(ort, "n2")
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("n1", "n2"), askedFor)
            assertEquals("n2", (suggestions.shown().reply as Suggestion.Reply).answered)
        }

    @Test
    fun closed_while_running_stays_closed() =
        runTest(haupt.dispatcher) {
            val suggestions = suggestions()
            suggestions.suggestReply(ort, "n1")
            testScheduler.advanceUntilIdle()
            suggestions.closeReply(ort)
            reply.complete("Gern.")
            testScheduler.advanceUntilIdle()
            assertNull(suggestions.shown().reply)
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

    /** An own reply below does not matter as long as the other one is open (#11902). */
    @Test
    fun the_open_message_is_answered_like_reply() {
        val theirs = nachricht("n1", Body.Text("Passt es?"))
        val mine = nachricht("n2", Body.Text("Ja")).copy(fromMe = true)
        assertEquals("n1", antwortziel(listOf(theirs, mine), Stapel(setOf("n1")))?.id)
        assertEquals("n2", antwortziel(listOf(theirs, mine), Stapel(setOf("n1", "n2")))?.id)
        assertNull(antwortziel(emptyList(), Stapel()))
    }

    private companion object {
        const val ORIGIN = "von Ollama qwen3:8b"
    }
}
