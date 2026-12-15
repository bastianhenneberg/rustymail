package de.rustymail.app

import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.kern.Bild
import de.rustymail.kern.Blockart
import de.rustymail.kern.Datei
import de.rustymail.kern.Einfuegung
import de.rustymail.kern.Eingebettet
import de.rustymail.kern.Inlinebild
import de.rustymail.kern.Lauf
import de.rustymail.kern.Schreibblock
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Schriftgroesse

/**
 * Die freien Funktionen des Kerns ohne .so: so weit nachgebaut, wie die
 * Tests der ViewModels sie brauchen. Was der Kern genau tut, prüft
 * `cargo test`; hier geht es darum, dass die App sie richtig benutzt.
 */
class SchreibhilfeAttrappe : Schreibhilfe {
    val eingefuegt = mutableListOf<String>()

    override fun neuesDokument(signatur: String?) =
        Schreibdokument(
            listOf(absatz("")) + signatur?.let { listOf(absatz("")) + it.lines().map(::absatz) }.orEmpty(),
        )

    override fun zitatDokument(
        antwort: Boolean,
        signatur: String?,
        einleitung: String,
        original: Schreibdokument,
    ): Schreibdokument {
        val bloecke = neuesDokument(signatur).bloecke.toMutableList()
        bloecke += absatz("")
        bloecke += einleitung.trimEnd('\n').lines().map(::absatz)
        if (!antwort) bloecke += absatz("")
        bloecke += original.bloecke.map { if (antwort) it.copy(zitat = it.zitat + 1u) else it }
        return Schreibdokument(bloecke)
    }

    override fun alsText(dokument: Schreibdokument) =
        dokument.bloecke
            .joinToString("\n") { block ->
                val zitat = if (block.zitat > 0u) ">".repeat(block.zitat.toInt()) + " " else ""
                val marke = if (block.art is Blockart.Aufzaehlung) "- " else ""
                zitat + marke + block.laeufe.joinToString("") { it.text }
            }.trimEnd()

    override fun ausText(text: String) =
        Schreibdokument(
            text.lines().map { zeile ->
                val tiefe = zeile.takeWhile { it == '>' }.length
                val rest = zeile.drop(tiefe).removePrefix(" ")
                absatz(rest).copy(zitat = tiefe.toUInt())
            },
        )

    /** `<b>` wird fett, `<table>` bewahrt, alles andere Text. */
    override fun ausHtml(html: String): Schreibdokument {
        val bloecke =
            Regex("<table.*?</table>|<p>(.*?)</p>").findAll(html).map { treffer ->
                if (treffer.value.startsWith("<table")) {
                    Schreibblock(
                        Blockart.Bewahrt(treffer.value),
                        0u,
                        Schriftgroesse.NORMAL,
                        de.rustymail.kern.Ausrichtung.LINKS,
                        emptyList(),
                    )
                } else {
                    val innen = treffer.groupValues[1]
                    val laeufe =
                        Regex("<b>(.*?)</b>|([^<]+)").findAll(innen).map {
                            if (it.value.startsWith("<b>")) {
                                lauf(it.groupValues[1]).copy(fett = true)
                            } else {
                                lauf(
                                    it.value,
                                )
                            }
                        }
                    absatz("").copy(laeufe = laeufe.toList())
                }
            }
        return Schreibdokument(bloecke.toList().ifEmpty { listOf(absatz("")) })
    }

    override fun einfuegen(html: String): Einfuegung {
        eingefuegt += html
        val hinweise = if (html.contains("<script")) listOf("Beim Bereinigen entfernt: Skripte.") else emptyList()
        return Einfuegung(ausHtml(html.replace(Regex("<script>.*?</script>"), "")), emptyList(), hinweise)
    }

    override fun bildVorbereiten(datei: Datei): Eingebettet {
        val kennung = "bild.${datei.dateiname}@rustymail"
        return Eingebettet(
            Bild(kennung, datei.dateiname, "image/png", datei.inhalt),
            Inlinebild(kennung, 10u, 10u, datei.dateiname.substringBefore('.')),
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
}

fun lauf(text: String) = Lauf(text, false, false, false, false, null, null, null)

fun absatz(text: String) =
    Schreibblock(
        Blockart.Absatz,
        0u,
        Schriftgroesse.NORMAL,
        de.rustymail.kern.Ausrichtung.LINKS,
        if (text.isEmpty()) emptyList() else listOf(lauf(text)),
    )
