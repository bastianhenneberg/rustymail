package de.rustymail.app.einstellungen

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.MailFont
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.ReadingOrder
import de.rustymail.app.konto
import de.rustymail.app.push.Distributor
import de.rustymail.app.push.PushState
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class EinstellungenScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var stand by mutableStateOf(Meldestand(an = true, erlaubt = true))
    private var aussehen by mutableStateOf(Aussehen(Modus.SYSTEM, Farbschema.STANDARD))
    private var freigaben by mutableStateOf(listOf("news@laden.example", "shop@beispiel.example"))
    private val gewaehlt = mutableListOf<Boolean>()
    private var erlauben = 0

    private val aktionen =
        object : EinstellungenAktionen {
            override fun konto(kontoId: String) = Unit

            override fun kontoHinzufuegen() = Unit

            override fun assistant() = Unit

            override fun darstellung(modus: Modus) {
                aussehen = aussehen.copy(modus = modus)
            }

            override fun farbschema(schema: Farbschema) {
                aussehen = aussehen.copy(farbschema = schema)
            }

            override val reading =
                object : ReadingActions {
                    override fun order(order: ReadingOrder) {
                        aussehen = aussehen.copy(readingOrder = order)
                    }

                    override fun attachments(place: AttachmentPlace) {
                        aussehen = aussehen.copy(attachmentPlace = place)
                    }

                    override fun font(font: MailFont) {
                        aussehen = aussehen.copy(mailFont = font)
                    }
                }

            override fun benachrichtigungen(an: Boolean) {
                gewaehlt += an
                stand = stand.copy(an = an)
            }

            override val push =
                object : PushActions {
                    override fun switch(on: Boolean) {
                        stand = stand.copy(push = stand.push.copy(on = on))
                    }

                    override fun choose(packageName: String) {
                        val chosen = stand.push.installed.first { it.packageName == packageName }
                        stand = stand.copy(push = stand.push.copy(distributor = chosen))
                    }
                }

            override fun erlauben() {
                erlauben++
            }

            override fun bilderfreigabeEntfernen(absender: String) {
                freigaben = freigaben - absender
            }

            override fun zurueck() = Unit
        }

    private fun zeigen() =
        compose.setContent {
            EinstellungenScreen(Kernstand(listOf(konto("k1")), freigaben), aussehen, stand, "1.4.2", aktionen)
        }

    @Test
    fun der_schalter_schaltet_die_benachrichtigungen() {
        zeigen()
        val schalter = compose.onNodeWithText("Bei neuer Post")
        schalter.performScrollTo().assertIsOn()
        schalter.performClick()
        schalter.assertIsOff()
        schalter.performClick()
        assertEquals(listOf(false, true), gewaehlt)
    }

    @Test
    fun das_farbschema_laesst_sich_waehlen_ohne_hell_und_dunkel_zu_aendern() {
        zeigen()
        compose.onNodeWithText("Dunkel").performScrollTo().performClick()
        compose.onNodeWithText("Standard").performScrollTo().assertIsSelected()
        compose
            .onNodeWithText("Bienenstock")
            .performScrollTo()
            .assertIsNotSelected()
            .performClick()
        compose.onNodeWithText("Bienenstock").assertIsSelected()
        compose.onNodeWithText("Standard").assertIsNotSelected()
        assertEquals(Aussehen(Modus.DUNKEL, Farbschema.BIENENSTOCK), aussehen)
    }

    @Test
    fun the_order_in_a_conversation_can_be_chosen() {
        zeigen()
        compose.onNodeWithText("Älteste Nachricht oben").performScrollTo().assertIsSelected()
        compose.onNodeWithText("Neueste Nachricht oben").performScrollTo().performClick()
        assertEquals(ReadingOrder.NEWEST_FIRST, aussehen.readingOrder)
        compose.onNodeWithText("Neueste Nachricht oben").assertIsSelected()
        compose.onNodeWithText("Älteste Nachricht oben").assertIsNotSelected()
    }

    /** #12060: above the mail, as before, unless chosen otherwise. */
    @Test
    fun the_place_of_the_attachments_can_be_chosen() {
        zeigen()
        compose.onNodeWithText("Über der Mail").performScrollTo().assertIsSelected()
        compose.onNodeWithText("Unter der Mail").performScrollTo().performClick()
        assertEquals(AttachmentPlace.BELOW, aussehen.attachmentPlace)
        compose.onNodeWithText("Unter der Mail").assertIsSelected()
        compose.onNodeWithText("Über der Mail").assertIsNotSelected()
    }

    /** As on the desktop: sans-serif unless chosen otherwise. */
    @Test
    fun the_font_for_mails_can_be_chosen() {
        zeigen()
        compose.onNodeWithText("Serifenlos").performScrollTo().assertIsSelected()
        compose.onNodeWithText("Mit Serifen").performScrollTo().performClick()
        assertEquals(MailFont.SERIF, aussehen.mailFont)
        compose.onNodeWithText("Mit Serifen").assertIsSelected()
        compose.onNodeWithText("Serifenlos").assertIsNotSelected()
    }

    @Test
    fun ein_freigegebener_absender_laesst_sich_entfernen() {
        zeigen()
        compose.onNodeWithText("shop@beispiel.example").performScrollTo().assertExists()
        compose.onNodeWithContentDescription("shop@beispiel.example entfernen").performScrollTo().performClick()
        assertEquals(listOf("news@laden.example"), freigaben)
        compose.onNodeWithText("shop@beispiel.example").assertDoesNotExist()
        compose.onNodeWithContentDescription("news@laden.example entfernen").performScrollTo().performClick()
        compose.onNodeWithText("Noch kein Absender", substring = true).assertExists()
    }

    @Test
    fun die_version_steht_da() {
        zeigen()
        compose.onNodeWithText("Version").performScrollTo().assertExists()
        compose.onNodeWithText("1.4.2").assertExists()
    }

    /** No crash, no dead switch: it says what is missing. */
    @Test
    fun without_a_distributor_push_says_what_is_missing() {
        stand = stand.copy(push = PushState(jmap = true))
        zeigen()
        compose
            .onNodeWithText(PUSH)
            .performScrollTo()
            .assertIsOff()
            .assertIsNotEnabled()
        compose.onNodeWithText("Dafür braucht das Handy eine App", substring = true).assertExists()
    }

    @Test
    fun with_a_distributor_push_can_be_switched() {
        stand = stand.copy(push = PushState(installed = listOf(NTFY), distributor = NTFY, jmap = true))
        zeigen()
        compose.onNodeWithText("Über ntfy.", substring = true).performScrollTo().assertExists()
        compose
            .onNodeWithText(PUSH)
            .assertIsOn()
            .performClick()
            .assertIsOff()
        assertEquals(false, stand.push.on)
        compose.onNodeWithText("IMAP", substring = true).assertDoesNotExist()
    }

    @Test
    fun of_several_distributors_one_can_be_chosen() {
        stand = stand.copy(push = PushState(installed = listOf(NTFY, OTHER), jmap = true))
        zeigen()
        compose.onNodeWithText("Wähle eine aus", substring = true).assertExists()
        compose.onNodeWithText("Sunup").performScrollTo().performClick()
        compose.onNodeWithText("Sunup").assertIsSelected()
        compose.onNodeWithText("Über Sunup.", substring = true).assertExists()
    }

    @Test
    fun imap_accounts_learn_that_push_is_not_for_them() {
        stand = stand.copy(push = PushState(installed = listOf(NTFY), distributor = NTFY, imap = true))
        zeigen()
        compose.onNodeWithText(PUSH).performScrollTo().assertIsNotEnabled()
        compose.onNodeWithText("Bei IMAP-Konten", substring = true).assertExists()
    }

    @Test
    fun a_problem_with_push_is_shown() {
        val both = PushState(installed = listOf(NTFY), distributor = NTFY, jmap = true, imap = true)
        stand = stand.copy(push = both.copy(problem = "Nein."))
        zeigen()
        compose.onNodeWithText("Nein.").performScrollTo().assertExists()
        compose.onNodeWithText("Bei IMAP-Konten", substring = true).assertExists()
    }

    @Test
    fun ohne_erlaubnis_fuehrt_erlauben_ins_system() {
        stand = Meldestand(an = true, erlaubt = false)
        zeigen()
        compose.onNodeWithText("Erlauben").performScrollTo().performClick()
        assertEquals(1, erlauben)
        // Ausgeschaltet fehlt nichts: kein Hinweis.
        compose.onNodeWithText("Bei neuer Post").performClick()
        compose.onNodeWithText("Erlauben").assertDoesNotExist()
    }

    private companion object {
        const val PUSH = "Auch bei geschlossener App"
        val NTFY = Distributor("io.heckel.ntfy", "ntfy")
        val OTHER = Distributor("org.unifiedpush.distributor.sunup", "Sunup")
    }
}
