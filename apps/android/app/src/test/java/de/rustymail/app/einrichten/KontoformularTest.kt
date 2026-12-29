package de.rustymail.app.einrichten

import de.rustymail.app.XmlTexts
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountSettings
import de.rustymail.core.AuthMethod
import de.rustymail.core.ConnectionSettings
import de.rustymail.core.MailProtocol
import de.rustymail.core.TlsMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KontoformularTest {
    @Test
    fun jmap_nimmt_443_mit_und_speichert_kein_smtp() {
        val jmap = protokollWechseln(Kontoformular(), MailProtocol.JMAP)
        assertEquals("443", jmap.imapPort)
        val entwurf =
            entwurf(
                XmlTexts.GERMAN,
                jmap
                    .copy(
                        adresse = "rustymail-test@beispiel.example",
                        passwort = "x",
                        imapHost = "mail.beispiel.example",
                        smtpHost = "smtp",
                    ),
            )
        assertEquals(MailProtocol.JMAP, entwurf.protocol)
        assertEquals(443.toUShort(), entwurf.connection.port)
        assertEquals(TlsMode.TLS, entwurf.connection.tlsMode)
        assertNull(entwurf.connection.smtpHost)
        assertNull(entwurf.connection.smtpPort)
        // Ein selbst eingetragener Port bleibt beim Wechsel stehen.
        assertEquals("8443", protokollWechseln(jmap.copy(imapPort = "8443"), MailProtocol.IMAP).imapPort)
        assertEquals("993", protokollWechseln(jmap, MailProtocol.IMAP).imapPort)
    }

    @Test
    fun jmap_belegt_keinen_imap_server_vor() {
        val leer = Kontoformular(protokoll = MailProtocol.JMAP, imapPort = "443")
        assertEquals("", vorbelegen(leer, leer.copy(adresse = "lena@beispiel.example")).imapHost)
        // Der Postausgang zieht weiter mit: Er bleibt für einen Wechsel zurück stehen.
        assertEquals("smtp.beispiel.example", vorbelegen(leer, leer.copy(adresse = "lena@beispiel.example")).smtpHost)

        // Erst IMAP mit Vorbelegung, dann JMAP: Die Vorbelegung geht mit,
        // zurück zu IMAP kommt sie wieder.
        val imap = vorbelegen(Kontoformular(), Kontoformular(adresse = "lena@beispiel.example"))
        assertEquals("imap.beispiel.example", imap.imapHost)
        val jmap = protokollWechseln(imap, MailProtocol.JMAP)
        assertEquals("", jmap.imapHost)
        assertEquals("imap.beispiel.example", protokollWechseln(jmap, MailProtocol.IMAP).imapHost)

        // Selbst Eingetragenes bleibt in beide Richtungen stehen.
        val eigen = imap.copy(imapHost = "mail.beispiel.example")
        assertEquals("mail.beispiel.example", protokollWechseln(eigen, MailProtocol.JMAP).imapHost)
        val jmapEigen = protokollWechseln(eigen, MailProtocol.JMAP)
        assertEquals("mail.beispiel.example", protokollWechseln(jmapEigen, MailProtocol.IMAP).imapHost)
    }

    @Test
    fun die_leseverschluesselung_setzt_den_port() {
        val tls = Kontoformular(adresse = "a@b.example", passwort = "x", imapHost = "mail.b.example")
        assertEquals(false, tls.starttls)
        val starttls = leseverschluesselungWaehlen(tls, starttls = true)
        assertEquals("143", starttls.imapPort)
        assertEquals(true, starttls.starttls)
        assertEquals(TlsMode.STARTTLS, entwurf(XmlTexts.GERMAN, starttls).connection.tlsMode)
        val zurueck = leseverschluesselungWaehlen(starttls, starttls = false)
        assertEquals("993", zurueck.imapPort)
        assertEquals(TlsMode.TLS, entwurf(XmlTexts.GERMAN, zurueck).connection.tlsMode)
        // Ein eigener Port bleibt stehen, die Wahl gilt trotzdem.
        val eigen = leseverschluesselungWaehlen(tls.copy(imapPort = "3143"), starttls = true)
        assertEquals("3143", eigen.imapPort)
        assertEquals(TlsMode.STARTTLS, entwurf(XmlTexts.GERMAN, eigen).connection.tlsMode)
        // JMAP ist immer HTTPS, was immer im Formular steht.
        val jmap = protokollWechseln(eigen, MailProtocol.JMAP)
        assertEquals(TlsMode.TLS, entwurf(XmlTexts.GERMAN, jmap).connection.tlsMode)
    }

    private val einstellungen =
        AccountSettings(
            id = "k1",
            label = "Arbeit",
            address = "abgleich@localhost",
            senderName = "Lena",
            protocol = MailProtocol.IMAP,
            connection =
                ConnectionSettings(
                    host = "10.0.2.2",
                    port = 3993u,
                    username = "abgleich",
                    tlsMode = TlsMode.TLS,
                    jmapSession = null,
                    authMethod = AuthMethod.PASSWORD,
                    provider = null,
                    smtpHost = "10.0.2.2",
                    smtpPort = 3465u,
                ),
            signature = "Gruss",
            area = AccountArea.PRIVATE,
        )

    @Test
    fun bearbeiten_ohne_neues_passwort_laesst_das_alte_stehen() {
        val formular = formular(einstellungen)
        assertEquals("abgleich", formular.benutzer)
        assertEquals("3993", formular.imapPort)
        assertEquals("", formular.passwort)
        val aenderung = aenderung(XmlTexts.GERMAN, formular.copy(imapPort = "993"), "Arbeit", AuthMethod.PASSWORD)
        assertNull(aenderung.secret)
        assertEquals(993.toUShort(), aenderung.connection.port)
        assertEquals("10.0.2.2", aenderung.connection.smtpHost)
        assertEquals("Lena", aenderung.senderName)
        val neu = aenderung(XmlTexts.GERMAN, formular.copy(passwort = "neu"), "Arbeit", AuthMethod.PASSWORD)
        assertEquals("neu", neu.secret)
    }
}
