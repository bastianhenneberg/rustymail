@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.schreiben

import de.rustymail.app.Hauptthread
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.XmlTexts
import de.rustymail.app.absatz
import de.rustymail.app.lesen.Summary
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AssistantException
import de.rustymail.core.AssistantSource
import de.rustymail.core.ComposeDocument
import de.rustymail.core.CoreInterface
import de.rustymail.core.DocumentRange
import de.rustymail.core.Tone
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The core here does not know sending: that call would fail the test. */
class WritingAssistantTest {
    @get:Rule val haupt = Hauptthread()

    private var source: AssistantSource = AssistantSource.Anthropic("claude-sonnet-5-5")
    private var answer: (String) -> String = { it.replace("wircklich", "wirklich") }
    private val sent = mutableListOf<String>()
    private var document = ComposeDocument(listOf(absatz("Das ist wircklich gut"), absatz("Zitat").copy(quote = 1u)))
    private var replaced = 0

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override fun assistantSetting() = source

            override suspend fun assistantProofread(
                accountId: String,
                text: String,
            ): String {
                sent += "$accountId: $text"
                return answer(text)
            }

            override suspend fun assistantRephrase(
                accountId: String,
                text: String,
                tone: Tone,
            ): String {
                sent += "$accountId $tone: $text"
                return answer(text)
            }
        }

    private val draft =
        object : WritingDraft {
            override val accountId = "k1"

            override fun document() = this@WritingAssistantTest.document

            override fun selection(): DocumentRange? = null

            override fun replace(document: ComposeDocument) {
                this@WritingAssistantTest.document = document
                replaced++
            }
        }

    private fun writing() =
        WritingAssistant(
            quelle(kern),
            CoroutineScope(haupt.dispatcher),
            XmlTexts.GERMAN,
            SchreibhilfeAttrappe(),
            draft,
            haupt.dispatcher,
        ) { "Kern: ${it.javaClass.simpleName}" }

    @Test
    fun a_correction_is_a_preview_until_it_is_adopted() =
        runTest(haupt.dispatcher) {
            val writing = writing()
            writing.proofread()
            testScheduler.advanceUntilIdle()
            assertEquals("the quote stays here", listOf("k1: Das ist wircklich gut"), sent)
            val preview = writing.state.value.panel as WritingPanel.Preview
            assertEquals("Das ist wirklich gut", preview.new)
            assertEquals("von Claude", preview.origin)
            assertFalse(preview.rephrased)
            assertEquals(0, replaced)

            writing.adopt()
            assertEquals(
                ComposeDocument(listOf(absatz("Das ist wirklich gut"), absatz("Zitat").copy(quote = 1u))),
                document,
            )
            assertNull(writing.state.value.panel)
        }

    @Test
    fun discarding_changes_nothing() =
        runTest(haupt.dispatcher) {
            val writing = writing()
            writing.rephrase(Tone.SHORTER)
            testScheduler.advanceUntilIdle()
            assertTrue((writing.state.value.panel as WritingPanel.Preview).rephrased)
            assertEquals(listOf("k1 SHORTER: Das ist wircklich gut"), sent)
            writing.close()
            writing.adopt()
            assertEquals(0, replaced)
        }

    /** The text changed under the preview: nothing is put in, and it says so. */
    @Test
    fun a_changed_text_is_left_alone() =
        runTest(haupt.dispatcher) {
            val writing = writing()
            writing.proofread()
            testScheduler.advanceUntilIdle()
            document = ComposeDocument(listOf(absatz("Ganz anders")))
            writing.adopt()
            assertEquals(0, replaced)
            assertEquals(
                WritingPanel.Note("Der Text hat sich seit der Anfrage geändert. Es wurde nichts eingesetzt."),
                writing.state.value.panel,
            )
        }

    @Test
    fun the_same_answer_and_an_empty_text_are_plain_sentences() =
        runTest(haupt.dispatcher) {
            answer = { it }
            val writing = writing()
            writing.proofread()
            testScheduler.advanceUntilIdle()
            assertEquals(WritingPanel.Note("Keine Fehler gefunden."), writing.state.value.panel)
            writing.rephrase(Tone.CLEARER)
            testScheduler.advanceUntilIdle()
            assertEquals(WritingPanel.Note("Der Text ist gleich geblieben."), writing.state.value.panel)
            sent.clear()
            document = ComposeDocument(listOf(absatz("")))
            writing.proofread()
            testScheduler.advanceUntilIdle()
            assertEquals(WritingPanel.Note("Es gibt noch keinen eigenen Text."), writing.state.value.panel)
            assertEquals(emptyList<String>(), sent)
        }

    @Test
    fun errors_read_as_sentences_about_the_own_text() =
        runTest(haupt.dispatcher) {
            val writing = writing()
            answer = { throw AssistantException.TooLong(120_000uL, 80_000uL) }
            writing.proofread()
            testScheduler.advanceUntilIdle()
            val notice = (writing.state.value.panel as WritingPanel.Trouble).notice as Summary.Failed
            assertTrue(notice.text, notice.text.startsWith("Der Text ist zu lang für den Assistenten ("))
            answer = { throw AssistantException.NoConsent("k1") }
            writing.proofread()
            testScheduler.advanceUntilIdle()
            assertEquals(
                WritingPanel.Trouble(
                    Summary.Hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt."),
                ),
                writing.state.value.panel,
            )
        }

    @Test
    fun without_a_source_there_are_no_buttons() =
        runTest(haupt.dispatcher) {
            val writing = writing()
            writing.refresh()
            testScheduler.advanceUntilIdle()
            assertTrue(writing.state.value.available)
            source = AssistantSource.Off
            writing.refresh()
            testScheduler.advanceUntilIdle()
            assertFalse(writing.state.value.available)
        }
}
