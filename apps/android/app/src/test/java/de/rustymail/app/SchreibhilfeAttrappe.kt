package de.rustymail.app

import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.core.BlockKind
import de.rustymail.core.ComposeBlock
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.DiffKind
import de.rustymail.core.DiffPiece
import de.rustymail.core.DocumentGap
import de.rustymail.core.DocumentRange
import de.rustymail.core.DraftFile
import de.rustymail.core.EmbeddedImage
import de.rustymail.core.FontSize
import de.rustymail.core.InlineImage
import de.rustymail.core.Insertion
import de.rustymail.core.OwnText
import de.rustymail.core.RevisedDocument
import de.rustymail.core.Run

/**
 * Die freien Funktionen des Kerns ohne .so: so weit nachgebaut, wie die
 * Tests der ViewModels sie brauchen. Was der Kern genau tut, prüft
 * `cargo test`; hier geht es darum, dass die App sie richtig benutzt.
 */
class SchreibhilfeAttrappe : Schreibhilfe {
    val eingefuegt = mutableListOf<String>()

    override fun neuesDokument(signatur: String?) =
        ComposeDocument(
            listOf(absatz("")) + signatur?.let { listOf(absatz("")) + it.lines().map(::absatz) }.orEmpty(),
        )

    override fun zitatDokument(
        antwort: Boolean,
        signatur: String?,
        einleitung: String,
        original: ComposeDocument,
    ): ComposeDocument {
        val bloecke = neuesDokument(signatur).blocks.toMutableList()
        bloecke += absatz("")
        bloecke += einleitung.trimEnd('\n').lines().map(::absatz)
        if (!antwort) bloecke += absatz("")
        bloecke += original.blocks.map { if (antwort) it.copy(quote = it.quote + 1u) else it }
        return ComposeDocument(bloecke)
    }

    override fun alsText(dokument: ComposeDocument) =
        dokument.blocks
            .joinToString("\n") { block ->
                val zitat = if (block.quote > 0u) ">".repeat(block.quote.toInt()) + " " else ""
                val marke = if (block.kind is BlockKind.Bullet) "- " else ""
                zitat + marke + block.runs.joinToString("") { it.text }
            }.trimEnd()

    override fun ausText(text: String) =
        ComposeDocument(
            text.lines().map { zeile ->
                val tiefe = zeile.takeWhile { it == '>' }.length
                val rest = zeile.drop(tiefe).removePrefix(" ")
                absatz(rest).copy(quote = tiefe.toUInt())
            },
        )

    /** `<b>` wird fett, `<table>` bewahrt, alles andere Text. */
    override fun ausHtml(html: String): ComposeDocument {
        val bloecke =
            Regex("<table.*?</table>|<p>(.*?)</p>").findAll(html).map { treffer ->
                if (treffer.value.startsWith("<table")) {
                    ComposeBlock(
                        BlockKind.Preserved(treffer.value),
                        0u,
                        FontSize.NORMAL,
                        de.rustymail.core.TextAlign.LEFT,
                        emptyList(),
                    )
                } else {
                    val innen = treffer.groupValues[1]
                    val laeufe =
                        Regex("<b>(.*?)</b>|([^<]+)").findAll(innen).map {
                            if (it.value.startsWith("<b>")) {
                                lauf(it.groupValues[1]).copy(bold = true)
                            } else {
                                lauf(
                                    it.value,
                                )
                            }
                        }
                    absatz("").copy(runs = laeufe.toList())
                }
            }
        return ComposeDocument(bloecke.toList().ifEmpty { listOf(absatz("")) })
    }

    override fun einfuegen(html: String): Insertion {
        eingefuegt += html
        val hinweise = if (html.contains("<script")) listOf("Beim Bereinigen entfernt: Skripte.") else emptyList()
        return Insertion(ausHtml(html.replace(Regex("<script>.*?</script>"), "")), emptyList(), hinweise)
    }

    override fun bildVorbereiten(datei: DraftFile): EmbeddedImage {
        val kennung = "bild.${datei.fileName}@rustymail"
        return EmbeddedImage(
            ComposeImage(kennung, datei.fileName, "image/png", datei.content),
            InlineImage(kennung, 10u, 10u, datei.fileName.substringBefore('.')),
        )
    }

    override fun verweis(eingabe: String): String? =
        when {
            eingabe.contains(':') && !eingabe.startsWith("https:") && !eingabe.startsWith("mailto:") -> null
            eingabe.contains(':') -> eingabe
            eingabe.contains('@') -> "mailto:$eingabe"
            eingabe.contains('.') -> "https://$eingabe"
            else -> null
        }

    /** The core knows more; here `www.…` and addresses are enough. */
    override fun suggestLink(text: String): String? =
        text.trim().takeIf { ' ' !in it && (it.startsWith("www.") || it.contains('@')) }?.let(::verweis)

    /** Own text here: every unquoted block with text; the selection is the core's matter. */
    override fun ownText(
        document: ComposeDocument,
        selection: DocumentRange?,
    ): OwnText {
        val lines = document.blocks.filter(::isOwn).map(::textOf)
        return if (lines.isEmpty()) OwnText.Nothing else OwnText.Found(lines.joinToString("\n"))
    }

    override fun reviseDocument(
        document: ComposeDocument,
        selection: DocumentRange?,
        old: String,
        new: String,
    ): RevisedDocument? {
        if (ownText(document, selection) != OwnText.Found(old)) return null
        val lines = new.lines().iterator()
        return RevisedDocument(ComposeDocument(document.blocks.map { if (isOwn(it)) absatz(lines.next()) else it }), 0u)
    }

    override fun documentGaps(document: ComposeDocument) =
        document.blocks.flatMapIndexed { index, block ->
            if (block.quote > 0u) return@flatMapIndexed emptyList()
            Regex("""\[\p{L}[^\]]*\]""")
                .findAll(textOf(block))
                .map {
                    DocumentGap(index.toUInt(), it.range.first.toUInt(), it.range.last.toUInt() + 1u, it.value)
                }.toList()
        }

    override fun textDiff(
        old: String,
        new: String,
    ) = listOf(DiffPiece(DiffKind.REMOVED, old), DiffPiece(DiffKind.ADDED, new))

    private fun textOf(block: ComposeBlock) = block.runs.joinToString("") { it.text }

    private fun isOwn(block: ComposeBlock) = block.quote == 0u && textOf(block).isNotBlank()
}

fun lauf(text: String) = Run(text, false, false, false, false, null, null, null)

fun absatz(text: String) =
    ComposeBlock(
        BlockKind.Paragraph,
        0u,
        FontSize.NORMAL,
        de.rustymail.core.TextAlign.LEFT,
        if (text.isEmpty()) emptyList() else listOf(lauf(text)),
    )
