@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.aktualisierung

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.IOException

@RunWith(RobolectricTestRunner::class)
class AktualisierungTest {
    private var fragen = 0
    private var jetzt = 0L
    private var github: () -> String? = { antwort() }

    private fun TestScope.aktualisierung(app: String) =
        Aktualisierung(app, this, { jetzt }) {
            fragen++
            github()
        }

    private fun TestScope.hinweisFuer(app: String): Fassung? {
        val aktualisierung = aktualisierung(app)
        aktualisierung.nachsehen()
        advanceUntilIdle()
        return aktualisierung.neuere.value
    }

    @Test
    fun nennt_nur_eine_neuere_fassung() =
        runTest {
            assertEquals(Fassung(0, 2, 0), hinweisFuer("0.1.9"))
            assertNull("gleich", hinweisFuer("0.2.0"))
            assertNull("älter", hinweisFuer("0.10.0"))
            assertEquals(3, fragen)
        }

    @Test
    fun ein_bau_ohne_release_nummer_fragt_nicht() =
        runTest {
            assertNull(hinweisFuer("611eac4"))
            assertEquals(0, fragen)
        }

    @Test
    fun ohne_release_bleibt_es_still() =
        runTest {
            github = { null }
            assertNull("Absage des Servers", hinweisFuer("0.1.0"))
            github = { "[]" }
            assertNull("noch kein Release", hinweisFuer("0.1.0"))
        }

    @Test
    fun fragt_erst_nach_sechs_stunden_wieder() =
        runTest {
            val aktualisierung = aktualisierung("0.2.0")
            aktualisierung.nachsehen()
            aktualisierung.nachsehen()
            advanceUntilIdle()
            jetzt = SECHS_STUNDEN - 1
            aktualisierung.nachsehen()
            advanceUntilIdle()
            assertEquals(1, fragen)

            github = { antwort(neuestes = "android-v0.3.0") }
            jetzt = SECHS_STUNDEN
            aktualisierung.nachsehen()
            advanceUntilIdle()
            assertEquals(2, fragen)
            assertEquals(Fassung(0, 3, 0), aktualisierung.neuere.value)
        }

    @Test
    fun ohne_netz_still_und_beim_naechsten_mal_wieder() =
        runTest {
            github = { throw IOException("kein Netz") }
            val aktualisierung = aktualisierung("0.1.0")
            aktualisierung.nachsehen()
            advanceUntilIdle()
            assertNull(aktualisierung.neuere.value)

            github = { antwort() }
            aktualisierung.nachsehen()
            advanceUntilIdle()
            assertEquals(Fassung(0, 2, 0), aktualisierung.neuere.value)
        }

    private companion object {
        const val SECHS_STUNDEN = 6 * 60 * 60 * 1000L
    }
}
