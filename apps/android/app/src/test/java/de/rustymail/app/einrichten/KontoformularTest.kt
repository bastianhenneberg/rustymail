package de.rustymail.app.einrichten

import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Kontoeinstellungen
import de.rustymail.kern.Protokoll
import de.rustymail.kern.Verbindungsdaten
import de.rustymail.kern.Verschluesselung
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KontoformularTest {
    @Test
    fun jmap_nimmt_443_mit_und_speichert_kein_smtp() {
        val jmap = protokollWechseln(Kontoformular(), Protokoll.JMAP)
        assertEquals("443", jmap.imapPort)
        val entwurf =
            entwurf(
                jmap
                    .copy(
                        adresse = "rustymail-test@beispiel.de",
                        passwort = "x",
                        imapHost = "mail.beispiel.de",
                        smtpHost = "smtp",
                    ),
            )
        assertEquals(Protokoll.JMAP, entwurf.protokoll)
        assertEquals(443.toUShort(), entwurf.verbindung.port)
        assertEquals(Verschluesselung.TLS, entwurf.verbindung.verschluesselung)
        assertNull(entwurf.verbindung.smtpHost)
        assertNull(entwurf.verbindung.smtpPort)
        // Ein selbst eingetragener Port bleibt beim Wechsel stehen.
        assertEquals("8443", protokollWechseln(jmap.copy(imapPort = "8443"), Protokoll.IMAP).imapPort)
        assertEquals("993", protokollWechseln(jmap, Protokoll.IMAP).imapPort)
    }

    @Test
    fun jmap_belegt_keinen_imap_server_vor() {
        val leer = Kontoformular(protokoll = Protokoll.JMAP, imapPort = "443")
        assertEquals("", vorbelegen(leer, leer.copy(adresse = "lena@beispiel.de")).imapHost)
        // Der Postausgang zieht weiter mit: Er bleibt für einen Wechsel zurück stehen.
        assertEquals("smtp.beispiel.de", vorbelegen(leer, leer.copy(adresse = "lena@beispiel.de")).smtpHost)

        // Erst IMAP mit Vorbelegung, dann JMAP: Die Vorbelegung geht mit,
        // zurück zu IMAP kommt sie wieder.
        val imap = vorbelegen(Kontoformular(), Kontoformular(adresse = "lena@beispiel.de"))
        assertEquals("imap.beispiel.de", imap.imapHost)
        val jmap = protokollWechseln(imap, Protokoll.JMAP)
        assertEquals("", jmap.imapHost)
        assertEquals("imap.beispiel.de", protokollWechseln(jmap, Protokoll.IMAP).imapHost)

        // Selbst Eingetragenes bleibt in beide Richtungen stehen.
        val eigen = imap.copy(imapHost = "mail.beispiel.de")
        assertEquals("mail.beispiel.de", protokollWechseln(eigen, Protokoll.JMAP).imapHost)
        val jmapEigen = protokollWechseln(eigen, Protokoll.JMAP)
        assertEquals("mail.beispiel.de", protokollWechseln(jmapEigen, Protokoll.IMAP).imapHost)
    }

    @Test
    fun die_leseverschluesselung_setzt_den_port() {
        val tls = Kontoformular(adresse = "a@b.de", passwort = "x", imapHost = "mail.b.de")
        assertEquals(false, tls.starttls)
        val starttls = leseverschluesselungWaehlen(tls, starttls = true)
        assertEquals("143", starttls.imapPort)
        assertEquals(true, starttls.starttls)
        assertEquals(Verschluesselung.STARTTLS, entwurf(starttls).verbindung.verschluesselung)
        val zurueck = leseverschluesselungWaehlen(starttls, starttls = false)
        assertEquals("993", zurueck.imapPort)
        assertEquals(Verschluesselung.TLS, entwurf(zurueck).verbindung.verschluesselung)
        // Ein eigener Port bleibt stehen, die Wahl gilt trotzdem.
        val eigen = leseverschluesselungWaehlen(tls.copy(imapPort = "3143"), starttls = true)
        assertEquals("3143", eigen.imapPort)
        assertEquals(Verschluesselung.STARTTLS, entwurf(eigen).verbindung.verschluesselung)
        // JMAP ist immer HTTPS, was immer im Formular steht.
        val jmap = protokollWechseln(eigen, Protokoll.JMAP)
        assertEquals(Verschluesselung.TLS, entwurf(jmap).verbindung.verschluesselung)
    }

    private val einstellungen =
        Kontoeinstellungen(
            id = "k1",
            beschriftung = "Arbeit",
            adresse = "abgleich@localhost",
            absendername = "Lena",
            protokoll = Protokoll.IMAP,
            verbindung =
                Verbindungsdaten(
                    host = "10.0.2.2",
                    port = 3993u,
                    benutzer = "abgleich",
                    verschluesselung = Verschluesselung.TLS,
                    jmapSitzung = null,
                    anmeldeart = Anmeldeart.PASSWORT,
                    anbieter = null,
                    smtpHost = "10.0.2.2",
                    smtpPort = 3465u,
                ),
            signatur = "Gruss",
        )

    @Test
    fun bearbeiten_ohne_neues_passwort_laesst_das_alte_stehen() {
        val formular = formular(einstellungen)
        assertEquals("abgleich", formular.benutzer)
        assertEquals("3993", formular.imapPort)
        assertEquals("", formular.passwort)
        val aenderung = aenderung(formular.copy(imapPort = "993"), "Arbeit", Anmeldeart.PASSWORT)
        assertNull(aenderung.geheimnis)
        assertEquals(993.toUShort(), aenderung.verbindung.port)
        assertEquals("10.0.2.2", aenderung.verbindung.smtpHost)
        assertEquals("Lena", aenderung.absendername)
        assertEquals("neu", aenderung(formular.copy(passwort = "neu"), "Arbeit", Anmeldeart.PASSWORT).geheimnis)
    }
}
