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
