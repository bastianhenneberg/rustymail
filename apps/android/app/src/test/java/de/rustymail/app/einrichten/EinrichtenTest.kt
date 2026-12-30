@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.einrichten

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AccountArea
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Health
import de.rustymail.core.NewAccount
import de.rustymail.core.TlsMode
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class EinrichtenTest {
    @get:Rule val haupt = Hauptthread()

    private val ausgefuellt =
        Kontoformular(
            adresse = "abgleich@localhost",
            passwort = "beispiel",
            imapHost = "10.0.2.2",
            imapPort = "3993",
            smtpHost = "10.0.2.2",
            smtpPort = "3465",
        )

    @Test
    fun die_adresse_belegt_die_server_vor_bis_jemand_sie_selbst_eintraegt() {
        val leer = Kontoformular()
        val eins = vorbelegen(leer, leer.copy(adresse = "lena@beispiel.example"))
        assertEquals("imap.beispiel.example", eins.imapHost)
        assertEquals("smtp.beispiel.example", eins.smtpHost)
        // Weitergetippt: zieht mit.
        val zwei = vorbelegen(eins, eins.copy(adresse = "lena@example.org"))
        assertEquals("imap.example.org", zwei.imapHost)
        // Selbst eingetragen: bleibt.
        val eigen = zwei.copy(imapHost = "mail.example.net")
        assertEquals("mail.example.net", vorbelegen(eigen, eigen.copy(adresse = "lena@x.example")).imapHost)
        // Auch nicht, wenn die Adresse beim Korrigieren kurz kein @ hat
        // (so auf dem Emulator gefunden: der eigene Server war danach leer).
        val ohneAt = vorbelegen(eigen, eigen.copy(adresse = "lena"))
        assertEquals("mail.example.net", ohneAt.imapHost)
        assertEquals("mail.example.net", vorbelegen(ohneAt, ohneAt.copy(adresse = "lena@y.example")).imapHost)
    }

    @Test
    fun aus_dem_formular_wird_ein_imap_entwurf_mit_adresse_als_benutzer() {
        val entwurf = entwurf(XmlTexts.GERMAN, ausgefuellt)
        assertEquals("abgleich@localhost", entwurf.connection.username)
        assertEquals(3993.toUShort(), entwurf.connection.port)
        assertEquals(TlsMode.TLS, entwurf.connection.tlsMode)
        assertEquals(3465.toUShort(), entwurf.connection.smtpPort)
        assertNull(entwurf.senderName)
        // STARTTLS ist eine eigene Wahl, auch auf einem eigenen Port (GreenMail: 3143).
        val starttls = entwurf(XmlTexts.GERMAN, ausgefuellt.copy(imapPort = "3143", starttls = true)).connection
        assertEquals(TlsMode.STARTTLS, starttls.tlsMode)
        assertEquals(3143.toUShort(), starttls.port)
    }

    @Test
    fun unbrauchbare_eingaben_sagen_warum() {
        assertThrows(CoreException.InvalidInput::class.java) {
            entwurf(XmlTexts.GERMAN, ausgefuellt.copy(adresse = "ohne-at"))
        }
        assertThrows(CoreException.InvalidInput::class.java) {
            entwurf(XmlTexts.GERMAN, ausgefuellt.copy(passwort = ""))
        }
        val port =
            assertThrows(CoreException.InvalidInput::class.java) {
                entwurf(XmlTexts.GERMAN, ausgefuellt.copy(imapPort = "99999"))
            }
        assertEquals("Der Port für den Posteingang ist keine Zahl zwischen 1 und 65535.", port.reason)
        val englisch =
            assertThrows(CoreException.InvalidInput::class.java) {
                entwurf(XmlTexts.ENGLISH, ausgefuellt.copy(adresse = "ohne-at"))
            }
        assertEquals("The address needs an @.", englisch.reason)
    }

    @Test
    fun ein_abgelehnter_zugang_wird_nicht_angelegt() =
        runTest(haupt.dispatcher) {
            var angelegt = 0
            val kern =
                object : CoreInterface by unbenutzterKern() {
                    override suspend fun checkDraft(
                        draft: NewAccount,
                        accountId: String?,
                    ) = Health.Broken("Passwort falsch")

                    override suspend fun createAccount(draft: NewAccount): String {
                        angelegt++
                        return "k1"
                    }
                }
            val einrichten = EinrichtenViewModel(quelle(kern), null, XmlTexts.GERMAN)
            einrichten.aendern { ausgefuellt }
            einrichten.anlegen()
            testScheduler.advanceUntilIdle()
            assertEquals("Passwort falsch", einrichten.zustand.value.meldung)
            assertFalse(einrichten.zustand.value.fertig)
            assertEquals(0, angelegt)
        }

    @Test
    fun ein_guter_zugang_wird_angelegt() =
        runTest(haupt.dispatcher) {
            var angelegt: NewAccount? = null
            val kern =
                object : CoreInterface by unbenutzterKern() {
                    override suspend fun checkDraft(
                        draft: NewAccount,
                        accountId: String?,
                    ) = Health.Good

                    override suspend fun createAccount(draft: NewAccount): String {
                        angelegt = draft
                        return "k1"
                    }
                }
            val einrichten = EinrichtenViewModel(quelle(kern), null, XmlTexts.GERMAN)
            einrichten.aendern { ausgefuellt }
            einrichten.anlegen()
            testScheduler.advanceUntilIdle()
            assertTrue(einrichten.zustand.value.fertig)
            assertEquals("beispiel", angelegt?.secret)
        }

    /** Private is chosen from the start and what the core stores anyway; business goes to the new account. */
    @Test
    fun the_chosen_area_goes_to_the_new_account() =
        runTest(haupt.dispatcher) {
            val areas = mutableListOf<Pair<String, AccountArea>>()
            var created = 0
            val kern =
                object : CoreInterface by unbenutzterKern() {
                    override suspend fun checkDraft(
                        draft: NewAccount,
                        accountId: String?,
                    ) = Health.Good

                    override suspend fun createAccount(draft: NewAccount): String = "k${++created}"

                    override suspend fun setAccountArea(
                        accountId: String,
                        area: AccountArea,
                    ) {
                        areas += accountId to area
                    }
                }
            for (area in listOf(null, AccountArea.BUSINESS)) {
                val setup = EinrichtenViewModel(quelle(kern), null, XmlTexts.GERMAN)
                assertEquals(AccountArea.PRIVATE, setup.zustand.value.area)
                area?.let(setup::chooseArea)
                setup.aendern { ausgefuellt }
                setup.anlegen()
                testScheduler.advanceUntilIdle()
                assertTrue(setup.zustand.value.fertig)
            }
            assertEquals(2, created)
            assertEquals(listOf("k2" to AccountArea.BUSINESS), areas)
        }
}
