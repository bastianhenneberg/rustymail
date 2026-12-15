@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.einstellungen

import de.rustymail.app.Hauptthread
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Kontoaenderung
import de.rustymail.kern.Kontoeinstellungen
import de.rustymail.kern.Protokoll
import de.rustymail.kern.Verbindungsdaten
import de.rustymail.kern.Verschluesselung
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class KontoViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val bearbeitet = mutableListOf<Kontoaenderung>()
    private val signaturen = mutableListOf<String?>()
    private val entfernt = mutableListOf<String>()

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun kontoEinstellungen(kontoId: String) =
                Kontoeinstellungen(
                    id = kontoId,
                    beschriftung = "abgleich@localhost",
                    adresse = "abgleich@localhost",
                    absendername = null,
                    protokoll = Protokoll.IMAP,
                    verbindung =
                        Verbindungsdaten(
                            "10.0.2.2",
                            3993u,
                            "abgleich@localhost",
                            Verschluesselung.TLS,
                            null,
                            Anmeldeart.PASSWORT,
                            null,
                            null,
                            null,
                        ),
                    signatur = null,
                )

            override suspend fun kontoBearbeiten(
                kontoId: String,
                aenderung: Kontoaenderung,
            ) {
                bearbeitet += aenderung
            }

            override suspend fun signaturSetzen(
                kontoId: String,
                signatur: String?,
            ) {
                signaturen += signatur
            }

            override suspend fun kontoEntfernen(kontoId: String) {
                entfernt += kontoId
            }
        }

    @Test
    fun speichern_schreibt_konto_und_signatur() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1")
            testScheduler.advanceUntilIdle()
            konto.beschriftungAendern("Testkonto")
            konto.signaturAendern("Viele Grüße\nLena")
            konto.aendern { it.copy(absendername = "Lena Sommer") }
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals("Testkonto", bearbeitet.single().beschriftung)
            assertEquals("Lena Sommer", bearbeitet.single().absendername)
            assertEquals(null, bearbeitet.single().geheimnis)
            assertEquals(listOf<String?>("Viele Grüße\nLena"), signaturen)
            assertEquals(Fertig.GESPEICHERT, konto.zustand.value.fertig)
        }

    @Test
    fun entfernen_entfernt() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1")
            testScheduler.advanceUntilIdle()
            konto.entfernen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), entfernt)
            assertEquals(Fertig.ENTFERNT, konto.zustand.value.fertig)
        }
}
