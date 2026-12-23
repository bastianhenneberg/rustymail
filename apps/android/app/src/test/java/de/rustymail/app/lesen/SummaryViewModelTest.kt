package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Assistentfehler
import de.rustymail.kern.Assistentlage
import de.rustymail.kern.Assistentquelle
import de.rustymail.kern.Assistentstand
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class SummaryViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private var source: Assistentquelle = Assistentquelle.Ollama("http://100.97.10.160:11434", "qwen3:8b")
    private var answer: () -> String = { "Lena und Jonas planen das Sommerfest." }
    private var known = Assistentlage(null, null, null)
    private var forgotten = 0

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override fun assistentEinstellung() = source

            override fun assistentLage(
                ordnerId: String,
                threadId: String,
            ) = known

            override fun assistentLageVergessen(
                ordnerId: String,
                threadId: String,
            ) {
                forgotten++
            }

            override suspend fun assistentZusammenfassen(
                ordnerId: String,
                threadId: String,
            ) = answer()
        }

    private fun summary() =
        SummaryViewModel(quelle(kern), Gespraechsort("k1/INBOX", "t1"), haupt.dispatcher) {
            "Kern: ${it.javaClass.simpleName}"
        }

    @Test
    fun a_summary_is_a_suggestion_with_its_origin() =
        runTest(haupt.dispatcher) {
            val summary = summary()
            testScheduler.advanceUntilIdle()
            assertTrue(summary.state.value.available)
            summary.summarize()
            assertEquals(Summary.Running("von Ollama qwen3:8b", ollama = true), summary.state.value.shown)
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
            answer = { throw Assistentfehler.KeineEinwilligung("k1") }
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
            answer = { throw Assistentfehler.OllamaNichtErreichbar("http://100.97.10.160:11434") }
            val summary = summary()
            testScheduler.advanceUntilIdle()
            summary.summarize()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Failed("Kern: OllamaNichtErreichbar", toSettings = true), summary.state.value.shown)

            answer = { throw Assistentfehler.Abgebrochen() }
            summary.summarize()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Failed("Kern: Abgebrochen", toSettings = false), summary.state.value.shown)
        }

    /** Counter-check: with the assistant off there is nothing to offer. */
    @Test
    fun off_offers_nothing() =
        runTest(haupt.dispatcher) {
            source = Assistentquelle.Aus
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
            known = Assistentlage(Assistentstand.Zusammenfassung("Schon da."), null, null)
            val summary = summary()
            testScheduler.advanceUntilIdle()
            assertEquals(Summary.Done("Schon da.", "von Ollama qwen3:8b"), summary.state.value.shown)
        }
}
