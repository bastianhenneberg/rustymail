package de.rustymail.app.einstellungen

import de.rustymail.app.Hauptthread
import de.rustymail.app.konto
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Assistentfehler
import de.rustymail.kern.Assistentquelle
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Ollamaangabe
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class AssistantViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private var stored: Assistentquelle = Assistentquelle.Aus
    private var key: String? = null
    private val consent = mutableMapOf<String, Long?>("k1" to null)
    private var unreachable = false

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun konten() = listOf(konto("k1"))

            override fun assistentEinstellung() = stored

            override fun assistentEinstellen(quelle: Assistentquelle): Assistentquelle {
                // As the core: another target resets every consent.
                if (quelle != stored) consent.keys.forEach { consent[it] = null }
                stored = quelle
                return quelle
            }

            override fun assistentEinwilligung(kontoId: String) = consent[kontoId]

            override fun assistentEinwilligen(
                kontoId: String,
                ja: Boolean,
            ): Long? = (if (ja) 1_000L else null).also { consent[kontoId] = it }

            override fun assistentSchluesselVorhanden() = key != null

            override fun assistentSchluesselSetzen(schluessel: String) {
                key = schluessel
            }

            override fun assistentSchluesselLoeschen() {
                key = null
            }

            override fun assistentOllamaPruefen(adresse: String) =
                Ollamaangabe(adresse, "Unverschlüsselt (http) zu einem anderen Rechner.".takeIf { "100." in adresse })

            override suspend fun assistentOllamaModelle(adresse: String): List<String> {
                if (unreachable) throw Assistentfehler.OllamaNichtErreichbar(adresse)
                return listOf("qwen3:8b", "llama3.1:8b")
            }
        }

    private fun page() =
        AssistantViewModel(quelle(kern), haupt.dispatcher) { "Satz des Kerns: ${it.javaClass.simpleName}" }

    @Test
    fun claude_is_saved_at_once_and_the_key_goes_to_the_vault() =
        runTest(haupt.dispatcher) {
            val page = page()
            testScheduler.advanceUntilIdle()
            page.choose(SourceChoice.CLAUDE)
            testScheduler.advanceUntilIdle()
            assertEquals(Assistentquelle.Anthropic("claude-sonnet-5-5"), stored)
            assertEquals(
                "Gespeichert. Der Text der Mails, die du zusammenfassen lässt, geht an Anthropic (USA).",
                page.state.value.feedback
                    ?.text,
            )

            page.storeKey("sk-test")
            testScheduler.advanceUntilIdle()
            assertEquals("sk-test", key)
            assertTrue(page.state.value.keyStored)
            page.removeKey()
            testScheduler.advanceUntilIdle()
            assertFalse(page.state.value.keyStored)
        }

    /** Ollama is saved only with a model; until then it stays chosen. */
    @Test
    fun ollama_is_saved_once_a_model_is_chosen() =
        runTest(haupt.dispatcher) {
            val page = page()
            testScheduler.advanceUntilIdle()
            page.choose(SourceChoice.OLLAMA)
            page.ollamaAddress("http://100.97.10.160:11434")
            testScheduler.advanceUntilIdle()
            assertEquals(Assistentquelle.Aus, stored)
            assertEquals(SourceChoice.OLLAMA, page.state.value.choice)
            assertEquals("Unverschlüsselt (http) zu einem anderen Rechner.", page.state.value.ollamaHint)

            page.fetchModels()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("qwen3:8b", "llama3.1:8b"), page.state.value.ollamaModels)
            page.ollamaModel("qwen3:8b")
            testScheduler.advanceUntilIdle()
            assertEquals(Assistentquelle.Ollama("http://100.97.10.160:11434", "qwen3:8b"), stored)
        }

    /** Opened again: the stored address keeps its note. */
    @Test
    fun a_stored_ollama_shows_its_note() =
        runTest(haupt.dispatcher) {
            stored = Assistentquelle.Ollama("http://100.97.10.160:11434", "qwen3:8b")
            val page = page()
            testScheduler.advanceUntilIdle()
            assertEquals(SourceChoice.OLLAMA, page.state.value.choice)
            assertEquals("Unverschlüsselt (http) zu einem anderen Rechner.", page.state.value.ollamaHint)
        }

    @Test
    fun an_unreachable_ollama_is_a_sentence_from_the_core() =
        runTest(haupt.dispatcher) {
            unreachable = true
            val page = page()
            page.choose(SourceChoice.OLLAMA)
            page.ollamaAddress("http://100.97.10.160:11434")
            page.fetchModels()
            testScheduler.advanceUntilIdle()
            val feedback = page.state.value.feedback
            assertEquals(Feedback(false, "Satz des Kerns: OllamaNichtErreichbar"), feedback)
            assertFalse(page.state.value.fetchingModels)
        }

    /** Another target switches the accounts off in the core; the page says so. */
    @Test
    fun switching_the_target_says_the_accounts_are_off_again() =
        runTest(haupt.dispatcher) {
            stored = Assistentquelle.Anthropic("claude-sonnet-5-5")
            val page = page()
            testScheduler.advanceUntilIdle()
            page.consent("k1", true)
            testScheduler.advanceUntilIdle()
            assertEquals(1_000L, page.state.value.consent["k1"])

            page.choose(SourceChoice.OFF)
            testScheduler.advanceUntilIdle()
            assertNull(page.state.value.consent["k1"])
            assertEquals(
                "Der Assistent ist aus. Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein.",
                page.state.value.feedback
                    ?.text,
            )
        }
}
