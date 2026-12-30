package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.height
import de.rustymail.app.XmlTexts
import de.rustymail.app.nachricht
import de.rustymail.app.ui.clockTime
import de.rustymail.core.Address
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.Body
import de.rustymail.core.ComposeKind
import de.rustymail.core.MailDocument
import de.rustymail.core.MessageInfo
import de.rustymail.core.QuoteFold
import de.rustymail.core.RemoteContentState
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Das Gespräch als Stapel: was offen steht, was eine Zeile ist, was gekürzt ist. */
@RunWith(RobolectricTestRunner::class)
class GespraechStapelTest {
    @get:Rule val compose = createComposeRule()

    private var zustand by mutableStateOf(GespraechZustand())

    private val aktionen =
        object : GespraechAktionen {
            override fun zurueck() = Unit

            override fun schreiben(
                art: ComposeKind,
                nachricht: MessageInfo,
            ) = Unit

            override fun umklappen(schritt: (Stapel) -> Stapel) {
                zustand = zustand.copy(stapel = schritt(zustand.stapel))
            }

            override fun markieren() = Unit

            override fun ungelesen() = Unit

            override fun archivieren() = Unit

            override fun loeschen() = Unit

            override fun schlummern(bis: Long) = Unit

            override fun ordnerHolen() = Unit

            override fun verschieben(nachOrdnerId: String) = Unit

            override fun meldungGezeigt() = Unit

            override fun summarize() = Unit

            override fun closeSummary() = Unit

            override fun suggestReply() = Unit

            override fun reviseReply(instruction: String) = Unit

            override fun openReply() = Unit

            override fun closeReply() = Unit

            override fun suggestFolder() = Unit

            override fun moveToSuggested(folder: Suggestion.Folder) = Unit

            override fun closeFolder() = Unit

            override fun assistantSettings() = Unit

            override fun openAttachment(anhang: AttachmentInfo) = Unit

            override fun shareAttachment(anhang: AttachmentInfo) = Unit
        }

    private val bilder =
        object : Bilderquelle {
            override val erlaubt = MutableStateFlow(emptySet<String>())
            override val stand = MutableStateFlow(emptyMap<String, RemoteContentState>())

            override fun erlauben(nachrichtId: String) = Unit

            override fun freigeben(
                absender: String,
                immer: Boolean,
            ) = Unit

            override fun anfrage(
                nachrichtId: String,
                adresse: String,
            ) = Abschottung.Antwort.ABGELEHNT
        }

    private fun mail(
        id: String,
        text: String = "Text $id",
    ) = nachricht(id, Body.Text(text)).copy(unread = false)

    private fun zeigen(vararg nachrichten: MessageInfo) {
        val liste = nachrichten.toList()
        zustand =
            GespraechZustand(liste, laedt = false, fassungen = fassungen(liste) { MailDocument(emptyList()) })
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder) }
    }

    private fun steht(text: String) = compose.onNodeWithText(text, substring = true).assertExists()

    private fun fehlt(text: String) = compose.onNodeWithText(text, substring = true).assertDoesNotExist()

    private fun openPanel() {
        compose.onNodeWithContentDescription("Anzeige").performScrollTo().performClick()
    }

    private fun antippen(text: String) = compose.onNodeWithText(text, substring = true).performScrollTo().performClick()

    @Test
    fun du_steht_an_eigenen_nachrichten_offen_wie_zugeklappt() {
        val ich = Address("Alex Ich", "ich@localhost")
        zeigen(
            mail("1").copy(from = ich, fromMe = true),
            mail("2"),
            mail("3").copy(from = ich, fromMe = true),
        )
        compose.onAllNodesWithText("Du", useUnmergedTree = true).assertCountEquals(2)
    }

    /** Gegenprobe: Der Name allein macht niemanden zum Ich. */
    @Test
    fun ohne_eigene_nachricht_steht_nirgends_du() {
        zeigen(mail("1"), mail("2"))
        compose.onAllNodesWithText("Du", useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun bekanntes_ist_eine_zeile_und_klappt_auf_und_zu() {
        val lang = "Anfang " + "wort ".repeat(60) + "Schluss"
        zeigen(mail("1", lang), mail("2"))
        fehlt("Schluss")
        antippen("Anfang")
        steht("Schluss")
        // The name shows the address (#2057); the rest of the header folds.
        recipients().performClick()
        fehlt("Schluss")
    }

    /** The line under the name in the header of the first open message. */
    private fun recipients() = compose.onAllNodesWithText("an abgleich@localhost", useUnmergedTree = true)[0]

    private val long = "rechnungen.und.mahnungen.kundenservice@abrechnung.stadtwerke-musterhausen.example"

    private fun fromLong(id: String) = mail(id).copy(from = Address("Stadtwerke", long))

    @Test
    fun a_tap_on_the_name_shows_the_address_and_folds_nothing() {
        zeigen(fromLong("1").copy(unread = true), mail("2").copy(unread = true))
        fehlt(long)
        compose.onNodeWithText("Stadtwerke").performClick()
        compose.onNodeWithText(long).assertIsDisplayed()
        assertEquals(setOf("1", "2"), zustand.stapel.offen)
    }

    /** Counter-check: only the name shows the address, not the edge of the line right under it. */
    @Test
    fun a_tap_beside_the_name_folds_and_shows_no_address() {
        zeigen(fromLong("1").copy(unread = true), mail("2").copy(unread = true))
        recipients().performTouchInput { click(topLeft + Offset(1f, 1f)) }
        assertEquals(setOf("2"), zustand.stapel.offen)
        fehlt(long)
    }

    @Test
    fun a_folded_message_opens_on_its_name_without_the_address() {
        zeigen(fromLong("1"), mail("2"))
        assertEquals(setOf("2"), zustand.stapel.offen)
        compose.onNodeWithText("Stadtwerke", useUnmergedTree = true).performClick()
        assertEquals(setOf("1", "2"), zustand.stapel.offen)
        fehlt(long)
    }

    /** Measured against the bare text: the tap costs the header no space, before or after. */
    @Test
    fun the_header_stays_as_high_as_its_text() {
        val state = GespraechZustand(listOf(fromLong("1")), laedt = false)
        compose.setContent {
            Column {
                Text(
                    "Bare",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                )
                GespraechScreen("Betreff", state, aktionen, bilder)
            }
        }

        fun bounds(text: String) = compose.onNodeWithText(text, useUnmergedTree = true).getBoundsInRoot()

        fun asBefore() {
            assertEquals(bounds("Bare").height, bounds("Stadtwerke").height)
            assertEquals(bounds("Stadtwerke").bottom, bounds("an abgleich@localhost").top)
        }
        asBefore()
        val name = bounds("Stadtwerke")
        compose.onNodeWithText("Stadtwerke").performClick()
        compose.onNodeWithText(long).assertIsDisplayed()
        asBefore()
        assertEquals(name, bounds("Stadtwerke"))
    }

    @Test
    fun aeltere_gelesene_stehen_gebuendelt_bis_jemand_tippt() {
        zeigen(*(1..7).map { mail("$it") }.toTypedArray())
        steht("3 weitere Nachrichten")
        steht("Text 1")
        fehlt("Text 2")
        fehlt("Text 4")
        steht("Text 5")
        antippen("3 weitere Nachrichten")
        fehlt("weitere Nachrichten")
        steht("Text 2")
    }

    /** Gegenprobe: Eine ungelesene in der Mitte verschwindet nie im Bündel. */
    @Test
    @Config(qualifiers = "h800dp")
    fun ungelesenes_bleibt_offen_statt_im_buendel() {
        zeigen(*(1..7).map { mail("$it").copy(unread = it == 4) }.toTypedArray())
        fehlt("weitere Nachrichten")
        steht("Text 4")
    }

    private val mitVerlauf =
        mail("2", "Passt so.${NL}Am Montag schrieb Lena:$NL> Alte Geschichte").copy(
            quoteFold = QuoteFold("Passt so.", 1u, null, null),
        )

    @Test
    fun der_verlauf_ist_eingeklappt_und_laesst_sich_zeigen() {
        zeigen(mail("1"), mitVerlauf)
        steht("Passt so.")
        fehlt("Alte Geschichte")
        openPanel()
        steht("1 zitierte Nachricht ausgeblendet")
        antippen("Verlauf zeigen")
        steht("Alte Geschichte")
        antippen("Verlauf ausblenden")
        fehlt("Alte Geschichte")
    }

    /** Gegenprobe: Was der Kern nicht als belegt gefaltet hat, steht ganz da. */
    @Test
    fun ein_unbelegter_verlauf_bleibt_stehen() {
        zeigen(mail("1"), mitVerlauf.copy(quoteFold = QuoteFold(null, 0u, null, null)))
        steht("Alte Geschichte")
        // Nothing to choose, no button.
        compose.onNodeWithContentDescription("Anzeige").assertDoesNotExist()
    }

    @Test
    fun die_wiederholte_signatur_ist_eine_zeile_und_laesst_sich_zeigen() {
        val brief = mail("2", "Bis morgen.$NL-- ${NL}Lena Sommer${NL}Werkstattweg 5")
        zeigen(mail("1"), brief.copy(quoteFold = QuoteFold(null, 0u, "Bis morgen.", "Lena Sommer · Werkstatt")))
        fehlt("Signatur wie zuvor")
        openPanel()
        steht("Signatur wie zuvor: Lena Sommer · Werkstatt")
        fehlt("Werkstattweg 5")
        antippen("Ganze Signatur")
        steht("Werkstattweg 5")
        antippen("Signatur kürzen")
        fehlt("Werkstattweg 5")
    }

    /** Gegenprobe: Die erste Signatur bleibt ganz, ohne Leiste. */
    @Test
    fun eine_erste_signatur_bleibt_ganz() {
        zeigen(mail("1"), mail("2", "Bis morgen.$NL-- ${NL}Werkstattweg 5"))
        steht("Werkstattweg 5")
        fehlt("Signatur")
        compose.onNodeWithContentDescription("Anzeige").assertDoesNotExist()
    }

    /** The time stands once: beside the date for the first open message of a day, at the name for the next. */
    @Test
    fun the_time_of_the_first_message_stands_beside_the_date() {
        val noon = 1_797_850_800_000L
        zeigen(
            mail("1").copy(sentAt = noon, unread = true),
            mail("2").copy(sentAt = noon + 60_000, unread = true),
        )
        val time = clockTime(XmlTexts.GERMAN, noon)
        compose.onAllNodesWithText(" · $time").assertCountEquals(1)
        compose.onNodeWithText(time).assertDoesNotExist()
        compose.onNodeWithText(clockTime(XmlTexts.GERMAN, noon + 60_000)).assertExists()
    }

    @Test
    fun ein_seitenstrang_sagt_worauf_er_antwortet() {
        zeigen(mail("1").copy(from = Address("Jana", "jana@localhost")), mail("2"), mail("3").copy(replyToId = "1"))
        steht("↳ auf Jana")
    }
}

private const val NL = "\n"
