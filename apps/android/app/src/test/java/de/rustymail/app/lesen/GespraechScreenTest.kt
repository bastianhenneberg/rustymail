package de.rustymail.app.lesen

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import de.rustymail.app.nachricht
import de.rustymail.kern.Abschnitt
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Block
import de.rustymail.kern.Dokument
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Schreibart
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class GespraechScreenTest {
    @get:Rule val compose = createComposeRule()

    private val geschrieben = mutableListOf<Pair<Schreibart, String>>()
    private val originale = mutableListOf<String>()

    private val aktionen =
        object : GespraechAktionen {
            override fun zurueck() = Unit

            override fun schreiben(
                art: Schreibart,
                nachricht: NachrichtAnsicht,
            ) {
                geschrieben += art to nachricht.id
            }

            override fun markieren() = Unit

            override fun ungelesen() = Unit

            override fun archivieren() = Unit

            override fun loeschen() = Unit

            override fun schlummern(bis: Long) = Unit

            override fun ordnerHolen() = Unit

            override fun verschieben(nachOrdnerId: String) = Unit

            override fun original(nachricht: NachrichtAnsicht) {
                originale += nachricht.id
            }

            override fun meldungGezeigt() = Unit
        }

    private fun absatz(
        text: String,
        ebene: UInt = 0u,
    ) = Block.Absatz(schlicht(text), ebene)

    private fun schlicht(text: String) = listOf(Abschnitt(text, fett = false, kursiv = false, verweis = null))

    private val html =
        Koerper.Html(
            dokument =
                Dokument(
                    listOf(
                        Block.Ueberschrift(1u, schlicht("Werkstattbrief")),
                        absatz("Liebe Leserin"),
                        Block.Listenpunkt(schlicht("Neue Hobelbank"), 0u, null),
                        absatz("Das Holz arbeitet immer", ebene = 1u),
                        Block.Bild("https://example.org/logo.png", "Logo"),
                        Block.Tabellenzeile(listOf("Termin", "Ort"), kopfzeile = true),
                    ),
                ),
            textErsatz = "",
            html = "",
        )

    @Test
    fun das_dokument_des_kerns_wird_block_fuer_block_gezeichnet() {
        val anhang = AnhangAnsicht("a1", "plan.pdf", "application/pdf", 2048u, inline = false, contentId = null)
        val brief = nachricht("n1", html).copy(anhaenge = listOf(anhang))
        val zustand = GespraechZustand(nachrichten = listOf(brief), laedt = false)
        compose.setContent { GespraechScreen("Brief aus der Werkstatt", zustand, aktionen) }
        compose.onNodeWithText("Liebe Leserin").assertExists()
        compose.onNodeWithText("Werkstattbrief").assertExists()
        compose.onNodeWithText("Neue Hobelbank").assertExists()
        compose.onNodeWithText("Das Holz arbeitet immer").assertExists()
        // Fremde Bilder werden nicht geladen, nur benannt.
        compose.onNodeWithText("Bild: Logo").assertExists()
        compose.onNodeWithText("Termin").assertExists()
        compose.onNodeWithText("📎 plan.pdf (2 KB)").assertExists()
        compose.onNodeWithText("Lena Sommer").assertExists()
    }

    @Test
    fun antworten_bezieht_sich_auf_die_letzte_nachricht() {
        val zustand =
            GespraechZustand(
                nachrichten = listOf(nachricht("n1", Koerper.Text("Erste")), nachricht("n2", Koerper.Text("Zweite"))),
                laedt = false,
            )
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen) }
        compose.onNodeWithText("Erste").assertExists()
        compose.onNodeWithText("Antworten").performClick()
        compose.onNodeWithText("Weiterleiten").performClick()
        assertEquals(listOf(Schreibart.ANTWORTEN to "n2", Schreibart.WEITERLEITEN to "n2"), geschrieben)
    }

    @Test
    fun eine_html_mail_bietet_das_original_an_eine_textmail_nicht() {
        val zustand =
            GespraechZustand(
                nachrichten = listOf(nachricht("n2", html), nachricht("n1", Koerper.Text("Schlicht"))),
                laedt = false,
            )
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen) }
        compose.onAllNodesWithText("Original anzeigen").assertCountEquals(1)
        compose.onNodeWithText("Original anzeigen").performScrollTo().performClick()
        assertEquals(listOf("n2"), originale)
    }
}
