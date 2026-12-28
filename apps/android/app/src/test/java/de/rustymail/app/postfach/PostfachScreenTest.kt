package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.width
import de.rustymail.app.aktualisierung.Aktualisierungshinweis
import de.rustymail.app.aktualisierung.Fassung
import de.rustymail.app.aktualisierung.Installationsstand
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.Ziel
import de.rustymail.app.konto
import de.rustymail.app.materialDismiss
import de.rustymail.app.ordner
import de.rustymail.app.zeile
import de.rustymail.core.Event
import de.rustymail.core.FolderRole
import de.rustymail.core.ListFilter
import de.rustymail.core.MoveReceipt
import de.rustymail.core.RefusedMoves
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadSummary
import de.rustymail.core.TrashContents
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
class PostfachScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val geoeffnet = mutableListOf<String>()
    private var einstellungen = 0
    private var geholt = 0
    private val gewaehlt = mutableListOf<String>()
    private val verschoben = mutableListOf<Pair<List<String>, String>>()
    private val marked = mutableListOf<String>()
    private val syncPressed = mutableListOf<String>()
    private val retried = mutableListOf<RefusedMoves>()
    private val trash = mutableListOf<String>()

    private val aktionen =
        object : PostfachAktionen {
            override fun kontoWaehlen(kontoId: String) = Unit

            override fun ordnerWaehlen(ordnerId: String) {
                gewaehlt += ordnerId
            }

            override fun filtern(filter: ListFilter) {
                gefiltert += filter
            }

            override fun sortieren(sortierung: SortOrder) {
                sortiert += sortierung
            }

            override fun aeltereHolen() {
                geholt++
            }

            override fun aktualisieren() = Unit

            override fun syncAccount(accountId: String) {
                syncPressed += accountId
            }

            override fun mehr() = Unit

            override fun oeffnen(zeile: ThreadSummary) {
                geoeffnet += zeile.threadId
            }

            override fun schreiben() = Unit

            override fun suchen() = Unit

            override fun kontoHinzufuegen() = Unit

            override fun einstellungen() {
                einstellungen++
            }

            override fun meldungGezeigt() = Unit

            override fun auswahlWechseln(threadId: String) {
                gewechselt += threadId
            }

            override fun auswahlAufheben() = Unit

            override fun wegraeumen(
                threadIds: List<String>,
                ziel: Ziel,
            ) {
                weggeraeumt += threadIds to ziel
            }

            override fun verschieben(
                threadIds: List<String>,
                nachOrdnerId: String,
            ) {
                verschoben += threadIds to nachOrdnerId
            }

            override fun setSeen(
                threadIds: List<String>,
                seen: Boolean,
            ) {
                marked += "seen=$seen ${threadIds.joinToString()}"
            }

            override fun setFlagged(
                threadIds: List<String>,
                flagged: Boolean,
            ) {
                marked += "flag=$flagged ${threadIds.joinToString()}"
            }

            override fun schlummern(
                threadIds: List<String>,
                bis: Long,
            ) = Unit

            override fun entwuerfeVerwerfen(schluessel: List<String>) = Unit

            override fun rueckgaengig(quittung: Quittung) {
                zurueckgenommen += quittung
            }

            override fun quittungGezeigt() {
                quittungen++
            }

            override fun retryMove(refused: RefusedMoves) {
                retried += refused
            }

            override fun refusedShown() = Unit

            override fun askEmptyTrash() {
                trash += "ask"
            }

            override fun confirmEmptyTrash() {
                trash += "confirm"
            }

            override fun cancelEmptyTrash() {
                trash += "cancel"
            }
        }

    private val gefiltert = mutableListOf<ListFilter>()
    private val sortiert = mutableListOf<SortOrder>()
    private var quittungen = 0
    private val gewechselt = mutableListOf<String>()
    private val weggeraeumt = mutableListOf<Pair<List<String>, Ziel>>()
    private val zurueckgenommen = mutableListOf<Quittung>()

    private val zustand =
        PostfachZustand(
            konten = listOf(konto()),
            kontoId = "k1",
            ordner = listOf(ordner("INBOX", FolderRole.INBOX, ungelesen = 7u), ordner("Sent", FolderRole.SENT)),
            ordnerId = "k1/INBOX",
            zeilen =
                listOf(
                    zeile("a", betreff = "Treffen am Donnerstag", ungelesen = true),
                    zeile("b", betreff = "Alt"),
                ),
            laedt = false,
        )

    @Test
    fun die_liste_zeigt_die_gespraeche_und_oeffnet_beim_antippen() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithText("Treffen am Donnerstag").performClick()
        assertEquals(listOf("a"), geoeffnet)
    }

    /** A subfolder sits right below its parent and further in (#11775 on the phone). */
    @Test
    fun the_drawer_shows_a_subfolder_below_and_right_of_its_parent() {
        val baum =
            listOf(
                ordner("Verein", FolderRole.OTHER),
                ordner("Privat", FolderRole.OTHER),
                ordner("Verein/Kasse", FolderRole.OTHER)
                    .copy(label = "Kasse", parentId = "k1/Verein"),
            )
        compose.setContent { PostfachScreen(zustand.copy(ordner = baum, ordnerId = null), aktionen) }
        compose.onNodeWithContentDescription("Ordner").performClick()
        val verein = compose.onNodeWithText("Verein").fetchSemanticsNode().boundsInRoot
        val kasse = compose.onNodeWithText("Kasse").fetchSemanticsNode().boundsInRoot
        val privat = compose.onNodeWithText("Privat").fetchSemanticsNode().boundsInRoot
        assertTrue(kasse.top > verein.top && kasse.top < privat.top)
        assertTrue(kasse.left > verein.left)
        assertEquals(verein.left, privat.left)
    }

    /** "2024" stood there alone, and nobody knew of what (#12045). */
    @Test
    fun move_to_shows_the_years_indented_below_the_archive() {
        val folders =
            listOf(
                ordner("Archiv", FolderRole.ARCHIVE),
                ordner("Kunden", FolderRole.OTHER),
                ordner("Archiv/2024", FolderRole.OTHER).copy(label = "2024", parentId = "k1/Archiv"),
            )
        val stand = zustand.copy(ordner = folders, ordnerId = "k1/Archiv", auswahl = setOf("a"))
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Verschieben …").performClick()
        // The closed drawer has the same names; meant are those of the dialog.
        val place = { text: String -> compose.onNode(hasText(text) and hasAnyAncestor(isDialog())) }
        // The archive itself is where the mail lies: a heading, no target.
        place("Archiv").assertIsNotEnabled()
        val row = { text: String -> place(text).fetchSemanticsNode().boundsInRoot }
        assertTrue(row("2024").top > row("Archiv").top && row("2024").top < row("Kunden").top)
        assertTrue(row("2024").left > row("Archiv").left)
        assertEquals(row("Archiv").left, row("Kunden").left)
        place("2024").performClick()
        assertEquals(listOf(listOf("a") to "k1/Archiv/2024"), verschoben)
    }

    @Test
    fun die_schublade_zeigt_die_ordner_mit_ungelesenen() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.onNodeWithText("7").assertExists()
        compose.onNodeWithText("Sent").performClick()
        assertEquals(listOf("k1/Sent"), gewaehlt)
    }

    /** Sie standen unter allen Ordnern, und niemand fand sie (#11623). */
    @Test
    fun die_einstellungen_sind_auch_mit_vielen_ordnern_in_sicht() {
        val viele = (1..40).map { ordner("Projekt $it", FolderRole.OTHER) }
        compose.setContent { PostfachScreen(zustand.copy(ordner = viele), aktionen) }
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.onNodeWithText("Projekt 40").assertIsNotDisplayed()
        compose.onNodeWithText("Einstellungen").assertIsDisplayed().performClick()
        assertEquals(1, einstellungen)
    }

    @Test
    fun zurueck_schliesst_erst_die_schublade() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        val zurueck = compose.activity.onBackPressedDispatcher
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.waitForIdle()
        // Offen hält die Schublade Zurück fest, statt die App gehen zu lassen …
        assertTrue(compose.runOnUiThread { zurueck.hasEnabledCallbacks() })
        compose.runOnUiThread { zurueck.onBackPressed() }
        compose.waitForIdle()
        // … und gibt es frei, sobald sie zu ist: Das nächste Zurück verlässt die App.
        assertFalse(compose.runOnUiThread { zurueck.hasEnabledCallbacks() })
    }

    @Test
    fun neue_post_oben_bleibt_sichtbar_wenn_die_liste_oben_steht() {
        // Genug Zeilen, dass die Liste über den Schirm reicht.
        val alte = (1..30).map { zeile("t$it", betreff = "Alt $it") }
        var stand by mutableStateOf(zustand.copy(zeilen = alte))
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Alt 1").assertIsDisplayed()
        stand = stand.copy(zeilen = listOf(zeile("neu", betreff = "Gerade gekommen")) + alte)
        compose.onNodeWithText("Gerade gekommen").assertIsDisplayed()
    }

    /** Bug #2005: the sentence of the core, and the button that tries again. */
    @Test
    fun a_refused_delete_offers_to_try_again() {
        val refused = RefusedMoves("k1/Spam", "k1/Trash", listOf("k1/Spam/1"), 1u)
        val notice = Event.MoveRefused("Nicht gelöscht: kein Recht", refused)
        compose.setContent { PostfachScreen(zustand.copy(refused = notice), aktionen) }
        compose.onNodeWithText("Nicht gelöscht: kein Recht").assertIsDisplayed()
        compose.onNodeWithText("Erneut versuchen").performClick()
        compose.waitForIdle()
        assertEquals(listOf(refused), retried)
    }

    private val inTrash =
        ordner("Trash", FolderRole.OTHER).let {
            zustand.copy(ordner = zustand.ordner + it, trashFolder = it, ordnerId = it.id)
        }

    @Test
    fun only_a_trash_with_mails_offers_to_empty_it() {
        var state by mutableStateOf(inTrash)
        compose.setContent { PostfachScreen(state, aktionen) }
        compose.onNodeWithText("Papierkorb leeren").performClick()
        assertEquals(listOf("ask"), trash)

        state = inTrash.copy(zeilen = emptyList())
        compose.onNodeWithText("Papierkorb leeren").assertDoesNotExist()
        // A filter that matches nothing does not mean there is nothing.
        state = inTrash.copy(zeilen = emptyList(), filter = ListFilter.UNREAD)
        compose.onNodeWithText("Papierkorb leeren").assertIsDisplayed()
        state = inTrash.copy(ordnerId = "k1/INBOX")
        compose.onNodeWithText("Papierkorb leeren").assertDoesNotExist()
    }

    @Test
    fun the_question_names_the_count_and_deletes_only_on_yes() {
        val asking = TrashStep.Asking(TrashContents("k1/Trash", 3u, emptyList(), null))
        compose.setContent { PostfachScreen(inTrash.copy(trashStep = asking), aktionen) }
        compose.onNodeWithText("3 Mails endgültig löschen?").assertIsDisplayed()
        compose.onNodeWithText("Das lässt sich nicht rückgängig machen.").assertIsDisplayed()
        compose.onNodeWithText("Abbrechen").performClick()
        assertEquals(listOf("cancel"), trash)
        compose.onNodeWithText("Endgültig löschen").performClick()
        assertEquals(listOf("cancel", "confirm"), trash)
    }

    /** With an unread one chosen the envelope sets seen; flag and spam sit behind ⋮. */
    @Test
    fun the_selection_bar_sets_seen_flags_and_moves_to_spam() {
        val spam = ordner("Junk", FolderRole.OTHER)
        compose.setContent { PostfachScreen(zustand.copy(auswahl = setOf("a", "b"), spamFolder = spam), aktionen) }
        compose.onNodeWithContentDescription("Als gelesen markieren").performClick()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Markieren").performClick()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Als Spam").performClick()
        assertEquals(listOf("seen=true a, b", "flag=true a, b"), marked)
        assertEquals(listOf(listOf("a", "b") to "k1/Junk"), verschoben)
    }

    /** Counter-check: all seen → the envelope sets unread; no spam folder → no „Als Spam". */
    @Test
    fun all_seen_sets_unread_and_without_spam_folder_there_is_no_spam() {
        compose.setContent { PostfachScreen(zustand.copy(auswahl = setOf("b")), aktionen) }
        compose.onNodeWithContentDescription("Als ungelesen markieren").performClick()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Als Spam").assertDoesNotExist()
        assertEquals(listOf("seen=false b"), marked)
    }

    /** values-en: the selection bar and its menu speak English. */
    @Test
    @Config(qualifiers = "en")
    fun the_selection_in_english() {
        compose.setContent { PostfachScreen(zustand.copy(auswahl = setOf("a", "b")), aktionen) }
        compose.onNodeWithText("2 selected").assertIsDisplayed()
        compose.onNodeWithContentDescription("More").performClick()
        compose.onNodeWithText("Snooze …").assertIsDisplayed()
        compose.onNodeWithText("Move …").assertIsDisplayed()
    }

    @Test
    fun in_einer_auswahl_waehlt_antippen_statt_zu_oeffnen_und_archiviert_alle() {
        compose.setContent { PostfachScreen(zustand.copy(auswahl = setOf("a")), aktionen) }
        compose.onNodeWithText("1 ausgewählt").assertIsDisplayed()
        compose.onNodeWithText("Alt").performClick()
        assertEquals(listOf("b"), gewechselt)
        assertEquals(emptyList<String>(), geoeffnet)
        compose.onNodeWithContentDescription("Archivieren").performClick()
        assertEquals(listOf(listOf("a") to Ziel.ARCHIV), weggeraeumt)
    }

    @Test
    fun ein_langer_druck_beginnt_die_auswahl() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithText("Alt").performTouchInput { longClick() }
        assertEquals(listOf("b"), gewechselt)
    }

    @Test
    fun die_leiste_bietet_rueckgaengig_an() {
        val verschiebung = MoveReceipt("k1/INBOX", "k1/Archive", 1u, listOf("<m@x>"), 0u, null, false)
        val quittung = Quittung("1 Gespräch archiviert", verschiebung)
        compose.setContent { PostfachScreen(zustand.copy(quittung = quittung), aktionen) }
        compose.onNodeWithText("Rückgängig").performClick()
        compose.waitForIdle()
        assertEquals(listOf(quittung), zurueckgenommen)
    }

    /** Zeigt die Leiste zu einem Umzug; [quittungen] zählt, wie oft sie als gezeigt gilt. */
    private fun umzugsleiste() {
        val verschiebung = MoveReceipt("k1/INBOX", "k1/Archive", 1u, listOf("<m@x>"), 0u, null, false)
        val quittung = Quittung("1 Gespräch archiviert", verschiebung)
        compose.setContent { PostfachScreen(zustand.copy(quittung = quittung), aktionen) }
        compose.onNodeWithText("1 Gespräch archiviert").assertIsDisplayed()
    }

    private fun leisteIstWegUndEinmalQuittiert() {
        compose.waitForIdle()
        compose.onNodeWithText("1 Gespräch archiviert").assertDoesNotExist()
        assertEquals(1, quittungen)
        assertEquals("der Umzug bleibt", emptyList<Quittung>(), zurueckgenommen)
    }

    /** Sie stand, bis jemand tippte, und verdeckte die letzten Mails (#11656). */
    @Test
    fun die_rueckgaengig_leiste_geht_von_selbst() {
        umzugsleiste()
        compose.mainClock.advanceTimeBy(8_000)
        compose.onNodeWithText("Rückgängig").assertIsDisplayed()
        assertEquals(0, quittungen)
        compose.mainClock.advanceTimeBy(4_000)
        leisteIstWegUndEinmalQuittiert()
    }

    @Test
    fun das_x_schliesst_die_rueckgaengig_leiste() {
        umzugsleiste()
        compose.onNodeWithContentDescription(materialDismiss()).performClick()
        leisteIstWegUndEinmalQuittiert()
    }

    @Test
    fun die_rueckgaengig_leiste_laesst_sich_wegwischen() {
        umzugsleiste()
        compose.onNodeWithText("1 Gespräch archiviert").performTouchInput { swipe(center, center + Offset(200f, 0f)) }
        leisteIstWegUndEinmalQuittiert()
    }

    private fun langeListe() {
        val viele = (1..30).map { zeile("t$it", betreff = "Mail $it") }
        compose.setContent { PostfachScreen(zustand.copy(zeilen = viele), aktionen) }
    }

    /** Der Knopf lag auf der letzten Mail, und weiter ging es nicht (#11656). */
    @Test
    fun die_letzte_mail_steht_am_listenende_ganz_ueber_dem_knopf() {
        langeListe()
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(29)
        val mail = compose.onNodeWithText("Mail 30").assertIsDisplayed().getBoundsInRoot()
        val knopf = compose.onNodeWithContentDescription("Schreiben").assertIsDisplayed().getBoundsInRoot()
        assertTrue("${mail.bottom} über ${knopf.top}", mail.bottom <= knopf.top)
    }

    @Test
    fun der_knopf_klappt_beim_herunterscrollen_zusammen_und_beim_hochscrollen_auf() {
        langeListe()
        val liste = compose.onNode(hasScrollToIndexAction())
        assertTrue("oben steht das Wort dabei", knopfbreite() > 80.dp)
        liste.performTouchInput { swipeUp() }
        assertEquals("nur der Stift", 56f, knopfbreite().value, 0.5f)
        // Am Ende bewegt weiteres Wischen nichts mehr; auch das ist kein Hochscrollen.
        repeat(8) { liste.performTouchInput { swipeUp() } }
        assertEquals("am Ende nur der Stift", 56f, knopfbreite().value, 0.5f)
        liste.performTouchInput { swipeDown(startY = centerY, endY = centerY + 200f) }
        assertTrue("mitten in der Liste wieder offen", knopfbreite() > 80.dp)
    }

    private fun knopfbreite() = compose.onNodeWithContentDescription("Schreiben").getBoundsInRoot().width

    @Test
    fun geschlummerte_zeigen_ihre_weckzeit() {
        val morgen = System.currentTimeMillis() + 24 * 60 * 60 * 1000L
        val zeilen = listOf(zeile("s", betreff = "Später").copy(snoozedUntil = morgen))
        compose.setContent { PostfachScreen(zustand.copy(zeilen = zeilen), aktionen) }
        compose.onNodeWithText("bis ", substring = true).assertIsDisplayed()
    }

    @Test
    fun eine_zurueckgeholte_zeile_wird_nicht_gleich_wieder_weggewischt() {
        var stand by mutableStateOf(zustand)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Alt").performTouchInput { swipeRight() }
        compose.waitForIdle()
        assertEquals(listOf(listOf("b") to Ziel.ARCHIV), weggeraeumt)
        // Die Zeile geht, und nach „Rückgängig" kommt sie mit demselben Schlüssel zurück.
        stand = stand.copy(zeilen = stand.zeilen.filter { it.threadId != "b" })
        compose.waitForIdle()
        stand = zustand
        compose.waitForIdle()
        compose.onNodeWithText("Alt").assertIsDisplayed()
        assertEquals(1, weggeraeumt.size)
    }

    @Test
    fun eine_neuere_fassung_steht_ueber_der_liste() {
        compose.setContent {
            PostfachScreen(zustand, aktionen) {
                Aktualisierungshinweis(Fassung(0, 2, 0), Installationsstand.Ruht, { true }, {}, {})
            }
        }
        val hinweis = compose.onNodeWithText("Neue Version 0.2.0").assertIsDisplayed()
        val zeile = compose.onNodeWithText("Alt").assertIsDisplayed()
        assertTrue(hinweis.getBoundsInRoot().bottom <= zeile.getBoundsInRoot().top)
    }

    @Test
    fun das_menue_filtert_und_sortiert() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithContentDescription("Filtern und sortieren").performClick()
        compose.onNodeWithText("Ungelesen").performClick()
        compose.onNodeWithContentDescription("Filtern und sortieren").performClick()
        // Was schon gilt, löst nichts aus.
        compose.onNodeWithText("Neueste zuerst").assertIsSelected().performClick()
        compose.onNodeWithContentDescription("Filtern und sortieren").performClick()
        compose.onNodeWithText("Absender A–Z").performClick()
        assertEquals(listOf(ListFilter.UNREAD), gefiltert)
        assertEquals(listOf(SortOrder.SENDER), sortiert)
    }

    @Test
    fun ein_aktiver_filter_steht_ueber_der_liste_und_geht_mit_einem_tipp() {
        var stand by mutableStateOf(zustand)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Ungelesen").assertDoesNotExist()
        stand = zustand.copy(filter = ListFilter.UNREAD, zeilen = emptyList())
        compose.onNodeWithText("Keine ungelesenen Mails in INBOX.").assertIsDisplayed()
        compose.onNodeWithText("Ungelesen").assertIsDisplayed().performClick()
        assertEquals(listOf(ListFilter.ALL), gefiltert)
    }

    @Test
    fun die_bueroklammer_steht_nur_an_mails_mit_anhang_und_der_filter_sagt_was_fehlt() {
        var stand by mutableStateOf(zustand)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithContentDescription("Mit Anhang").assertDoesNotExist()
        stand = zustand.copy(zeilen = zustand.zeilen.take(1).map { it.copy(hasAttachment = true) })
        compose.onNodeWithContentDescription("Mit Anhang", useUnmergedTree = true).assertIsDisplayed()

        compose.onNodeWithContentDescription("Filtern und sortieren").performClick()
        compose.onNodeWithText("Mit Anhang").performClick()
        assertEquals(listOf(ListFilter.WITH_ATTACHMENT), gefiltert)
        stand = zustand.copy(filter = ListFilter.WITH_ATTACHMENT, zeilen = emptyList())
        compose.onNodeWithText("Keine Mails mit Anhang in INBOX.").assertIsDisplayed()
        compose.onNodeWithText("Mit Anhang").assertIsDisplayed().performClick()
        assertEquals(listOf(ListFilter.WITH_ATTACHMENT, ListFilter.ALL), gefiltert)
    }

    @Test
    fun eine_andere_sortierung_steht_ueber_der_liste_und_geht_mit_einem_tipp() {
        var stand by mutableStateOf(zustand)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithContentDescription("Wieder neueste zuerst").assertDoesNotExist()
        stand = zustand.copy(filter = ListFilter.UNREAD, sortierung = SortOrder.SENDER)
        compose.onNodeWithText("Ungelesen").assertIsDisplayed()
        compose.onNodeWithText("Absender A–Z").assertIsDisplayed().performClick()
        assertEquals(listOf(SortOrder.NEWEST_FIRST), sortiert)
        // Der Filter bleibt.
        assertEquals(emptyList<ListFilter>(), gefiltert)
    }

    /** Der erste Abgleich holt nur die neuesten: „Älteste zuerst" darf nichts anderes behaupten. */
    @Test
    fun aelteste_zuerst_sagt_dass_aeltere_auf_dem_server_liegen_koennen() {
        var stand by mutableStateOf(zustand.copy(aeltereBeimServer = true))
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Nur Mails auf diesem Gerät", substring = true).assertDoesNotExist()
        stand = stand.copy(sortierung = SortOrder.OLDEST_FIRST)
        compose.onNodeWithText("Nur Mails auf diesem Gerät", substring = true).assertIsDisplayed()
        stand = stand.copy(aeltereBeimServer = false)
        compose.onNodeWithText("Nur Mails auf diesem Gerät", substring = true).assertDoesNotExist()
    }

    @Test
    fun aelteste_zuerst_bietet_aeltere_vom_server_an() {
        val stand = zustand.copy(aeltereBeimServer = true, sortierung = SortOrder.OLDEST_FIRST)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Ältere vom Server holen").performClick()
        assertEquals(1, geholt)
    }

    @Test
    fun das_ende_der_liste_sagt_wie_es_weitergeht() {
        val amEnde = zustand.copy(aeltereBeimServer = true, nachschub = Nachschub.Bereit)
        var stand by mutableStateOf(amEnde)
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Ältere Mails werden geholt …").assertIsDisplayed()

        stand = amEnde.copy(nachschub = Nachschub.Gescheitert("Der Server antwortet unerwartet: NO"))
        compose.onNodeWithText("Nicht geholt: Der Server antwortet unerwartet: NO").assertIsDisplayed()
        compose.onNodeWithText("Erneut versuchen").performClick()
        assertEquals(1, geholt)

        stand = amEnde.copy(nachschub = Nachschub.Offline)
        compose.onNodeWithText("Offline. Ältere Mails liegen auf dem Server.").assertIsDisplayed()

        stand = amEnde.copy(aeltereBeimServer = false, geblaettert = true)
        compose.onNodeWithText("Keine älteren Mails in diesem Ordner.").assertIsDisplayed()
    }

    /** Das Ende ist beim Start des Effekts ausser Sicht und vor der nächsten Komposition wieder da. */
    @Test
    fun schnelles_wischen_verschluckt_das_nachholen_nicht() {
        var amEnde by mutableStateOf(true)
        var stand by mutableStateOf(zustand.copy(weitereMarke = "m", nachschub = Nachschub.Bereit))
        var gerufen = 0
        compose.setContent {
            val neu = stand.weitereMarke == null
            SideEffect { if (neu) amEnde = false }
            AmEndeWeiter({ amEnde }, stand) { gerufen++ }
            LaunchedEffect(neu) { if (neu) amEnde = true }
        }
        compose.waitForIdle()
        assertEquals(1, gerufen)
        stand = stand.copy(weitereMarke = null)
        compose.waitForIdle()
        assertEquals(2, gerufen)
    }

    @Test
    fun entwuerfe_haben_kein_listenmenue() {
        val drafts = zustand.copy(ordner = listOf(ordner("Drafts", FolderRole.DRAFTS)), ordnerId = "k1/Drafts")
        compose.setContent { PostfachScreen(drafts, aktionen) }
        compose.onNodeWithContentDescription("Filtern und sortieren").assertDoesNotExist()
    }

    @Test
    fun eine_andere_sortierung_beginnt_oben() {
        val viele = (1..40).map { zeile("t$it", betreff = "Mail $it") }
        var stand by mutableStateOf(zustand.copy(zeilen = viele))
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(20)
        compose.onNodeWithText("Mail 40").assertDoesNotExist()
        stand = stand.copy(zeilen = viele.reversed(), listenstand = 1)
        compose.onNodeWithText("Mail 40").assertIsDisplayed()
    }

    @Test
    fun ohne_neuere_fassung_kein_hinweis() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithText("Alt").assertIsDisplayed()
        compose.onNodeWithText("Neue Version", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Aktualisieren").assertDoesNotExist()
    }

    @Test
    fun entwuerfe_heissen_wie_der_kern_sie_nennt() {
        val entwuerfe =
            zustand.copy(
                ordner = listOf(ordner("Drafts", FolderRole.DRAFTS)),
                ordnerId = "k1/Drafts",
                zeilen = listOf(zeile("e", betreff = "Angebot").copy(participants = listOf("An: Lena Sommer"))),
            )
        compose.setContent { PostfachScreen(entwuerfe, aktionen) }
        compose.onNodeWithText("An: Lena Sommer").assertIsDisplayed()
    }

    /** #11834: The arrow stands only at a conversation that has a reply. */
    @Test
    fun only_an_answered_row_carries_the_arrow() {
        val zeilen = listOf(zeile("offen"), zeile("fertig").copy(answered = true))
        compose.setContent { PostfachScreen(zustand.copy(zeilen = zeilen), aktionen) }
        compose.onNode(hasText("Betreff fertig") and hasContentDescription("Beantwortet")).assertIsDisplayed()
        compose.onNode(hasText("Betreff offen") and hasContentDescription("Beantwortet")).assertDoesNotExist()
    }

    /** #11907: every account has its own button; it does not choose the account. */
    @Test
    fun the_drawer_syncs_one_account_at_a_press() {
        val two = zustand.copy(konten = listOf(konto("k1"), konto("k2")), syncingAccounts = setOf("k1"))
        compose.setContent { PostfachScreen(two, aktionen) }
        // A turning icon never lets the clock rest.
        compose.mainClock.autoAdvance = false
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("k1@localhost jetzt abgleichen").assertIsNotEnabled()
        compose.onNodeWithContentDescription("k2@localhost jetzt abgleichen").performClick()
        compose.mainClock.advanceTimeBy(1_000)
        assertEquals(listOf("k2"), syncPressed)
        compose.onNodeWithContentDescription("k2@localhost jetzt abgleichen").assertIsDisplayed()
    }

    @Test
    fun a_failed_sync_shows_its_reason_at_the_account() {
        val reasons = mapOf("k1" to "Postfach nicht erreichbar: aus")
        val failed = zustand.copy(konten = listOf(konto("k1")), syncFailures = reasons)
        compose.setContent { PostfachScreen(failed, aktionen) }
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.onNodeWithText("Postfach nicht erreichbar: aus").assertIsDisplayed()
    }
}
