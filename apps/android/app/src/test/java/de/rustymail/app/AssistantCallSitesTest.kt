package de.rustymail.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Nothing the assistant does sends a mail, and only a tap moves one. Held
 * fast on the source, as on the desktop: a new caller of either has to be
 * written down here.
 */
class AssistantCallSitesTest {
    private val sources =
        File("src/main/java/de/rustymail/app")
            .walk()
            .filter { it.extension == "kt" }
            .associate { it.name to code(it.readText()) }

    @Test
    fun no_way_from_a_suggestion_to_sending() {
        assertTrue("only ${sources.size} files read", sources.size >= AT_LEAST_FILES)
        // The core sends for one single caller; the other one only passes the call on.
        val sending = callers(sources, "sendDraft")
        assertEquals(mapOf("HintergrundKern.kt" to 1, "SchreibenViewModel.kt" to 1), sending)
        // That one is called by the button (through the navigation) and by
        // „Trotzdem senden“ after an unclear attempt.
        assertEquals(mapOf("RustyMailNav.kt" to 1, "SchreibenViewModel.kt" to 1), callers(sources, "senden"))
        assertEquals(1, sources.values.sumOf { it.split("::senden").size - 1 })
        assertTrue("Sendeknopf(frei = bereit && !laeuft, laeuft, aktionen::senden)" in source("SchreibenScreen.kt"))
        assertEquals(mapOf("SchreibenScreen.kt" to 2, "RustyMailNav.kt" to 1), callers(sources, "versandKlaeren"))
    }

    @Test
    fun only_the_tap_moves() {
        val assistant = sources.filterKeys { it in ASSISTANT }
        assertEquals(ASSISTANT, assistant.keys)
        for (move in MOVES + "senden" + "sendDraft") {
            assertEquals(move, emptyMap<String, Int>(), callers(assistant, move))
        }
        assertEquals(mapOf("SuggestionCards.kt" to 1), callers(sources, "moveToSuggested"))
        assertTrue("Button(onClick = { actions.moveToSuggested(folder) })" in source("SuggestionCards.kt"))
        // The picked folder and the suggested one.
        val nav = source("RustyMailNav.kt")
        assertEquals(2, nav.split("gespraech.verschieben(").size - 1)
        val handler = nav.substringAfter("override fun moveToSuggested(").substringBefore("override fun ")
        assertTrue("gespraech.verschieben(" in handler)
    }

    /** The counter-proof: a planted call is found, a comment and a declaration are not. */
    @Test
    fun a_planted_call_is_found() {
        val planted =
            mapOf(
                "A.kt" to code("fun f() { kern.sendDraft(id) }"),
                "B.kt" to code("// kern.sendDraft(id)\n/* sendDraft(1) */\noverride suspend fun sendDraft(id: String)"),
                "C.kt" to code("fun g() = moveThreads(a, b, c)"),
            )
        assertEquals(mapOf("A.kt" to 1), callers(planted, "sendDraft"))
        assertEquals(mapOf("C.kt" to 1), callers(planted, "moveThreads"))
    }

    private fun source(name: String) = sources.getValue(name)

    private companion object {
        const val AT_LEAST_FILES = 80

        /** Everything the assistant consists of beside the settings. */
        val ASSISTANT =
            setOf(
                "Suggestions.kt",
                "SuggestionCards.kt",
                "SummaryViewModel.kt",
                "SummaryCard.kt",
                "WritingAssistant.kt",
                "WritingViews.kt",
                "PlainText.kt",
            )

        /** Every way in the app or the core that moves a conversation. */
        val MOVES =
            listOf(
                "moveThreads",
                "putThreadsAway",
                "snooze",
                "umziehen",
                "verschieben",
                "wegraeumen",
                "archivieren",
                "loeschen",
                "schlummern",
            )

        fun code(source: String) =
            source.replace(Regex("""/\*.*?\*/""", RegexOption.DOT_MATCHES_ALL), "").replace(Regex("""//.*"""), "")

        fun callers(
            sources: Map<String, String>,
            what: String,
        ): Map<String, Int> =
            sources
                .mapValues { (_, source) ->
                    Regex("""(?<!fun )(?<!fun CoreInterface\.)\b$what\(""").findAll(source).count()
                }.filterValues { it > 0 }
    }
}
