package de.rustymail.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * German (`values`) and English (`values-en`) have the same texts, each with
 * the same placeholders. Lint's `MissingTranslation` says the first, this
 * test both — and it runs with the unit tests, without Lint.
 *
 * The files are generated from the toml files in `crates/mail-texts/texts`; a gap here
 * means a generated file was edited by hand or the generator broke.
 */
class StringsCompleteTest {
    private val german = XmlTexts.GERMAN
    private val english = XmlTexts.ENGLISH

    @Test
    fun both_languages_have_every_text_with_the_same_placeholders() {
        val count = german.strings.size + german.plurals.size
        // Fewer means the reader broke, not that the texts are gone: an empty
        // file would pass every comparison below.
        assertTrue("only $count texts read", count >= AT_LEAST)
        assertEquals(emptyList<String>(), gaps(german.strings, english.strings))
        assertEquals(emptyList<String>(), gaps(german.plurals.flat(), english.plurals.flat()))
        for ((name, forms) in german.plurals + english.plurals) {
            assertEquals("$name needs one and other", setOf("one", "other"), forms.keys)
        }
    }

    @Test
    fun the_language_code_names_the_folder() {
        assertEquals("de", german.strings["language_code"])
        assertEquals("en", english.strings["language_code"])
    }

    /** The counter-proof: the comparison above finds each kind of gap. */
    @Test
    fun a_missing_or_different_text_is_found() {
        val de = mapOf("a" to "Antworten", "b" to "%1\$d von %2\$s", "c" to "Leer")
        assertEquals(emptyList<String>(), gaps(de, mapOf("a" to "Reply", "b" to "%2\$s: %1\$d", "c" to "Empty")))
        assertEquals(listOf("a: missing in English"), gaps(de, mapOf("b" to "%1\$d of %2\$s", "c" to "Empty")))
        val complete = mapOf("a" to "R", "b" to "%1\$d %2\$s", "c" to "E")
        assertEquals(listOf("z: missing in German"), gaps(de, complete + ("z" to "Z")))
        assertEquals(listOf("b: placeholders [%1\$d, %2\$s] and [%1\$d]"), gaps(de, complete + ("b" to "%1\$d of")))
        assertEquals(listOf("c: empty"), gaps(de, mapOf("a" to "R", "b" to "%1\$d %2\$s", "c" to " ")))
    }

    private fun Map<String, Map<String, String>>.flat(): Map<String, String> =
        entries.flatMap { (name, forms) -> forms.map { (quantity, text) -> "$name/$quantity" to text } }.toMap()

    private companion object {
        const val AT_LEAST = 350
        val PLACEHOLDER = Regex("""%\d+\$[sd]""")

        fun placeholders(text: String) = PLACEHOLDER.findAll(text).map { it.value }.toSortedSet()

        /** Every difference between the two languages, one line each. */
        fun gaps(
            de: Map<String, String>,
            en: Map<String, String>,
        ): List<String> =
            (de.keys + en.keys).sorted().mapNotNull { name ->
                val inGerman = de[name]
                val inEnglish = en[name]
                when {
                    inGerman == null -> {
                        "$name: missing in German"
                    }

                    inEnglish == null -> {
                        "$name: missing in English"
                    }

                    inGerman.isBlank() || inEnglish.isBlank() -> {
                        "$name: empty"
                    }

                    placeholders(inGerman) != placeholders(inEnglish) -> {
                        "$name: placeholders ${placeholders(inGerman)} and ${placeholders(inEnglish)}"
                    }

                    else -> {
                        null
                    }
                }
            }
    }
}
