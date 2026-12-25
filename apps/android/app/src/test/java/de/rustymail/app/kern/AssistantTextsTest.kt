package de.rustymail.app.kern

import de.rustymail.app.XmlTexts
import de.rustymail.core.AssistantSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AssistantTextsTest {
    private fun ollama(address: String) = AssistantSource.Ollama(address, "qwen3:8b")

    /** Every source names its target; off has none. As on the desktop, „Rechner“ becomes „Gerät“. */
    @Test
    fun the_target_sentence_says_where_the_text_goes() {
        assertNull(targetSentence(XmlTexts.GERMAN, AssistantSource.Off))
        assertEquals(
            "An Anthropic (USA) geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, " +
                "beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die " +
                "Namen deiner Ordner, " +
                CHANGING_A_REPLY +
                "bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.",
            targetSentence(XmlTexts.GERMAN, AssistantSource.Anthropic("claude-sonnet-5-5")),
        )
        assertEquals(
            "An das Ollama unter http://100.97.10.160:11434 geht nur, was du auf Knopfdruck bearbeiten " +
                "lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, " +
                "beim Ordnervorschlag dazu die Namen deiner Ordner, " +
                CHANGING_A_REPLY +
                "bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.",
            targetSentence(XmlTexts.GERMAN, ollama("http://100.97.10.160:11434")),
        )
        assertEquals(
            "Alles bleibt auf diesem Gerät (Ollama unter http://127.0.0.1:11434). Gelesen wird nur, was " +
                "du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim " +
                "Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, " +
                CHANGING_A_REPLY +
                "bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.",
            targetSentence(XmlTexts.GERMAN, ollama("http://127.0.0.1:11434")),
        )
    }

    /** Claude (subscription) is a computer's; a phone offers and names nothing for it. */
    @Test
    fun claude_subscription_has_no_sentence_on_the_phone() {
        assertNull(targetSentence(XmlTexts.GERMAN, AssistantSource.ClaudeSubscription(null, null)))
        assertNull(origin(XmlTexts.GERMAN, AssistantSource.ClaudeSubscription(null, null)))
    }

    @Test
    fun these_addresses_are_this_device() {
        listOf("http://127.0.0.1:11434", "http://localhost:11434", "http://LOCALHOST:11434/", "http://[::1]:11434")
            .forEach { assertTrue(it, onThisDevice(it)) }
    }

    /** Counter-check: names and other networks are not this device. */
    @Test
    fun other_addresses_are_not_this_device() {
        listOf(
            "http://192.168.1.20:11434",
            "http://localhost.example.org:11434",
            "http://127.example.org",
            "",
            "kein url",
        ).forEach { assertFalse(it, onThisDevice(it)) }
    }

    @Test
    fun the_origin_names_the_model() {
        assertEquals("von Ollama qwen3:8b", origin(XmlTexts.GERMAN, ollama("http://x:1")))
        assertEquals("von Claude", origin(XmlTexts.GERMAN, AssistantSource.Anthropic("claude-opus-5-5")))
        assertNull(origin(XmlTexts.GERMAN, AssistantSource.Off))
    }

    @Test
    fun english_sentences() {
        assertEquals(
            "Anthropic (USA) receives only what you have processed at the press of a button: the " +
                "conversation when summarizing, suggesting a reply and suggesting a folder, along with the " +
                "names of your folders when suggesting a folder, and along with the previous suggestion and " +
                "your instructions when changing a suggested reply, your own draft text when proofreading " +
                "and rephrasing.",
            targetSentence(XmlTexts.ENGLISH, AssistantSource.Anthropic("claude-sonnet-5-5")),
        )
        assertEquals("by Ollama qwen3:8b", origin(XmlTexts.ENGLISH, ollama("http://x:1")))
    }

    private companion object {
        /** What revising a suggested reply sends beyond the conversation. */
        const val CHANGING_A_REPLY =
            "beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, "
    }
}
