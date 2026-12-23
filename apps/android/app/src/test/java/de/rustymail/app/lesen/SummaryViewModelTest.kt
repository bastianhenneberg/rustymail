package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AssistantException
import de.rustymail.core.AssistantResult
import de.rustymail.core.AssistantSource
import de.rustymail.core.AssistantState
import de.rustymail.core.CoreInterface
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class SummaryViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private var source: AssistantSource = AssistantSource.Ollama("http://100.97.10.160:11434", "qwen3:8b")
    private var answer: () -> String = { "Lena und Jonas planen das Sommerfest." }
    private var known = AssistantState(null, null, null)
    private var forgotten = 0

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override fun assistantSetting() = source

            override fun assistantState(
                folderId: String,
                threadId: String,
            ) = known

            override fun assistantForgetState(
                folderId: String,
                threadId: String,
            ) {
                forgotten++
            }

            override suspend fun assistantSummarize(
                folderId: String,
                threadId: String,
            ) = answer()
        }

    private fun summary() =
        SummaryViewModel(quelle(kern), Gespraechsort("k1/INBOX", "t1"), haupt.dispatcher, XmlTexts.GERMAN) {
            "Kern: ${it.javaClass.simpleName}"
        }

    @Test
    fun a_summary_is_a_suggestion_with_its_origin() =
        runTest(haupt.dispatcher) {
            val summary = summary()
            testScheduler.advanceUntilIdle()
            assertTrue(summary.state.value.available)
            summary.summarize()
            assertEquals(Summary.Running("Ollama qwen3:8b", ollama = true), summary.state.value.shown)
            testScheduler.advanceUntilIdle()
            assertEquals(
                Summary.Done("Lena und Jonas planen das Sommerfest.", "von Ollama qwen3:8b"),
                summary.state.value.shown,
            )
            summary.close()
            testScheduler.advanceUntilIdle()
            assertNull(summary.state.value.shown)
            assertEquals(1, forgotten)
        }

    /** Without consent the core sends nothing; the conversation says so and shows the way. */
    @Test
    fun without_consent_there_is_a_hint_not_an_error() =
        runTest(haupt.dispatcher) {
            answer = { throw AssistantException.NoConsent("k1") }
            val summary = summary()
            testScheduler.advanceUntilIdle()
            summary.summarize()
            testScheduler.advanceUntilIdle()
            assertEquals(
                Summary.Hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt."),
                summary.state.value.shown,
            )
        }

    @Test
    fun errors_are_the_core_sentence_and_say_whether_settings_help() =
        runTest(haupt.dispatcher) {
            answer = { throw AssistantException.OllamaUnreachable("http://100.97.10.160:11434") }
            val summary = summary()
            testScheduler.advanceUntilIdle()
            summary.summarize()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Failed("Kern: OllamaUnreachable", toSettings = true), summary.state.value.shown)

            answer = { throw AssistantException.Truncated() }
            summary.summarize()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Failed("Kern: Truncated", toSettings = false), summary.state.value.shown)
        }

    /** Counter-check: with the assistant off there is nothing to offer. */
    @Test
    fun off_offers_nothing() =
        runTest(haupt.dispatcher) {
            source = AssistantSource.Off
            val summary = summary()
            testScheduler.advanceUntilIdle()
            assertFalse(summary.state.value.available)
            summary.summarize()
            assertNull(summary.state.value.shown)
        }

    /** Reopened: what the core still holds is shown again. */
    @Test
    fun a_known_summary_comes_back() =
        runTest(haupt.dispatcher) {
            known = AssistantState(AssistantResult.Summary("Schon da."), null, null)
            val summary = summary()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Done("Schon da.", "von Ollama qwen3:8b"), summary.state.value.shown)
        }

    /** In English the app's own sentences are English, the wait included. */
    @Test
    fun english_hints_are_english() {
        val en = XmlTexts.ENGLISH
        assertEquals(
            Summary.Hint("The assistant is not switched on for this account. Nothing was sent."),
            display(en, AssistantException.NoConsent("k1")) { "core" },
        )
        assertEquals(
            Summary.Failed("Too many requests to the model. Please try again in about 30 seconds.", toSettings = false),
            display(en, AssistantException.TooManyRequests(30u)) { "core" },
        )
        assertEquals(
            "Ollama qwen3:8b is summarizing …",
            runningSentence(en, Summary.Running("Ollama qwen3:8b", ollama = false)),
        )
    }
}
