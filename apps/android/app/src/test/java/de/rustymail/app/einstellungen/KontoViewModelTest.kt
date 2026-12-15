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
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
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

            override suspend fun signatur(kontoId: String) = htmlStand

            override suspend fun signaturArtSetzen(
                kontoId: String,
                art: Signaturart,
            ): Signatur {
                arten += art
                return htmlStand.copy(art = art)
            }

            override suspend fun htmlSignaturSetzen(
                kontoId: String,
                html: String,
            ): Signatur {
                htmls += html
                // Wie der Kern: bereinigt, und ein fremdes Bild bleibt fremd.
                htmlStand =
                    htmlStand.copy(
                        art = Signaturart.HTML,
                        html = html.replace("<script>x()</script>", ""),
                        fremdeBilder = if (html.contains("https://")) 1u else 0u,
                        hinweise = listOf("Beim Bereinigen entfernt: Skripte."),
                    )
                return htmlStand
            }

            override suspend fun signaturBilderUebernehmen(kontoId: String): Signatur {
                htmlStand =
                    htmlStand.copy(
                        html = htmlStand.html?.replace("https://logo.example/a.png", "cid:signatur.1@rustymail"),
                        fremdeBilder = 0u,
                        hinweise = emptyList(),
                    )
                return htmlStand
            }
        }

    private val arten = mutableListOf<Signaturart>()
    private val htmls = mutableListOf<String>()
    private var htmlStand =
        Signatur(
            art = Signaturart.TEXT,
            text = null,
            html = null,
            bilder = emptyList(),
            textfassung = "",
            fremdeBilder = 0u,
            hinweise = emptyList(),
        )

    @Test
    fun html_signatur_wird_bereinigt_uebernommen_und_ihre_bilder_geholt() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1")
            testScheduler.advanceUntilIdle()
            assertEquals(Signaturart.TEXT, konto.zustand.value.signaturart)
            konto.signaturartWaehlen(Signaturart.HTML)
            konto.htmlAendern("<p>Lena</p><img src=\"https://logo.example/a.png\"><script>x()</script>")
            konto.htmlUebernehmen()
            testScheduler.advanceUntilIdle()
            var stand = konto.zustand.value
            assertEquals(
                "die bereinigte Fassung steht im Feld",
                "<p>Lena</p><img src=\"https://logo.example/a.png\">",
                stand.html,
            )
            assertEquals(1u, stand.htmlSignatur?.fremdeBilder)
            assertEquals(listOf("Beim Bereinigen entfernt: Skripte."), stand.hinweise)

            konto.bilderUebernehmen()
            testScheduler.advanceUntilIdle()
            stand = konto.zustand.value
            assertEquals("<p>Lena</p><img src=\"cid:signatur.1@rustymail\">", stand.html)
            assertEquals(0u, stand.htmlSignatur?.fremdeBilder)

            // Zurück auf Text: Die Art geht an den Kern, die HTML-Fassung bleibt dort liegen.
            konto.signaturartWaehlen(Signaturart.TEXT)
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(Signaturart.TEXT), arten)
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
