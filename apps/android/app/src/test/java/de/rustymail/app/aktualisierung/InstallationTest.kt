@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.aktualisierung

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class InstallationTest {
    @get:Rule val ablage = TemporaryFolder()

    private val apk by lazy { File(ablage.root, "fassung.apk") }
    private val adressen = mutableListOf<String>()
    private val uebergeben = mutableListOf<File>()
    private var ablehnung: String? = null
    private var geladen = CompletableDeferred(Unit)
    private var beantwortet = CompletableDeferred(Unit)

    private fun TestScope.installation() =
        Installation(
            bereich = this,
            laden = { adresse, fortschritt ->
                adressen += adresse
                fortschritt(45)
                geladen.await()
                apk.apply { writeText("apk") }
            },
            ablehnung = { ablehnung },
            uebergeben = {
                assertTrue(it.exists())
                uebergeben += it
                beantwortet.await()
            },
        )

    @Test
    fun laedt_prueft_und_uebergibt() =
        runTest {
            geladen = CompletableDeferred()
            beantwortet = CompletableDeferred()
            val installation = installation()
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(Installationsstand.Laedt(45), installation.stand.value)

            geladen.complete(Unit)
            advanceUntilIdle()
            assertEquals(Installationsstand.BeiAndroid, installation.stand.value)
            assertEquals(listOf(FASSUNG.apk), adressen)
            assertEquals(listOf(apk), uebergeben)

            beantwortet.complete(Unit)
            advanceUntilIdle()
            assertEquals("verneint", Installationsstand.Ruht, installation.stand.value)
            assertFalse(apk.exists())
        }

    @Test
    fun ein_abgelehntes_apk_erreicht_android_nie() =
        runTest {
            ablehnung = "falsch"
            val installation = installation()
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(Installationsstand.Gescheitert("falsch"), installation.stand.value)
            assertEquals(emptyList<File>(), uebergeben)
            assertFalse(apk.exists())
        }

    @Test
    fun ein_fehler_steht_da_und_der_naechste_versuch_geht() =
        runTest {
            geladen = CompletableDeferred<Unit>().apply { completeExceptionally(Aktualisierungsfehler("kein Netz")) }
            val installation = installation()
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(Installationsstand.Gescheitert("kein Netz"), installation.stand.value)

            geladen = CompletableDeferred(Unit)
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(1, uebergeben.size)
        }

    @Test
    fun abbrechen_beim_laden_und_bei_der_frage() =
        runTest {
            geladen = CompletableDeferred()
            beantwortet = CompletableDeferred()
            val installation = installation()
            installation.starten(FASSUNG)
            advanceUntilIdle()
            installation.abbrechen()
            advanceUntilIdle()
            assertEquals(Installationsstand.Ruht, installation.stand.value)

            geladen.complete(Unit)
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(Installationsstand.BeiAndroid, installation.stand.value)
            installation.abbrechen()
            advanceUntilIdle()
            assertEquals(Installationsstand.Ruht, installation.stand.value)
            assertFalse(apk.exists())
        }

    @Test
    fun ein_zweiter_tipp_laedt_nicht_doppelt() =
        runTest {
            val installation = installation()
            installation.starten(FASSUNG)
            installation.starten(FASSUNG)
            advanceUntilIdle()
            assertEquals(1, adressen.size)
        }

    private companion object {
        val FASSUNG = Fassung(0, 2, 0)
    }
}
