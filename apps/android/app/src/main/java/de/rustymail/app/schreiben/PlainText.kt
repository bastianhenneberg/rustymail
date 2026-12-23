package de.rustymail.app.schreiben

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.core.ComposeDocument

/*
 * „Nur Text“ for the assistant: the core knows documents, so the text goes
 * there as one (every line a block) and only changed lines come back.
 */

/** [text] with the lines [revised] changed; all others stay byte for byte. */
internal fun revisedPlainText(
    text: String,
    revised: ComposeDocument,
    hilfe: Schreibhilfe,
): String {
    val before = hilfe.ausText(text).blocks
    val lines = text.split("\n")
    if (before.size != lines.size || revised.blocks.size != lines.size) return hilfe.alsText(revised)
    return lines.indices.joinToString("\n") { i ->
        if (revised.blocks[i] == before[i]) lines[i] else revised.blocks[i].runs.joinToString("") { it.text }
    }
}

/** Where the gaps stand in a plain text. */
internal fun plainGaps(
    text: String,
    hilfe: Schreibhilfe,
): List<IntRange> {
    if ('[' !in text) return emptyList()
    val starts = text.split("\n").runningFold(0) { start, line -> start + line.length + 1 }
    return hilfe.documentGaps(hilfe.ausText(text)).map { gap ->
        val start = starts[gap.block.toInt()]
        start + gap.from.toInt() until start + gap.until.toInt()
    }
}

/** Marks the gaps in the plain text field; the text itself stays. */
internal data class GapMarks(
    val gaps: List<IntRange>,
    val color: Color,
) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val marked = AnnotatedString.Builder(text)
        for (gap in gaps) {
            if (gap.last < text.length) marked.addStyle(SpanStyle(background = color), gap.first, gap.last + 1)
        }
        return TransformedText(marked.toAnnotatedString(), OffsetMapping.Identity)
    }
}
