package de.rustymail.app.aktualisierung

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import java.io.File
import java.io.IOException

/** Wie weit die neue Fassung ist. */
sealed interface Installationsstand {
    data object Ruht : Installationsstand

    data class Laedt(
        val prozent: Int,
    ) : Installationsstand

    /** Geprüft und übergeben; jetzt fragt Android. */
    data object BeiAndroid : Installationsstand

    data class Gescheitert(
        val meldung: String,
    ) : Installationsstand
}

/**
 * Der Weg von „Aktualisieren“ bis zur Frage des Systems: laden, prüfen,
 * übergeben. Er überlebt den Bildschirm ([bereich]), und die geladene Datei
 * ist danach immer weg. Glückt die Installation, beendet Android die App.
 */
class Installation(
    private val bereich: CoroutineScope,
    private val laden: suspend (String, (Int) -> Unit) -> File,
    private val ablehnung: suspend (File) -> String?,
    private val uebergeben: suspend (File) -> Unit,
) {
    private val fluss = MutableStateFlow<Installationsstand>(Installationsstand.Ruht)
    val stand: StateFlow<Installationsstand> = fluss.asStateFlow()

    private var lauf: Job? = null

    fun starten(fassung: Fassung) {
        val voriger = lauf
        if (voriger?.isActive == true) return
        lauf =
            bereich.launch {
                // Ein abgebrochener Lauf räumt erst noch seine Datei weg.
                voriger?.cancelAndJoin()
                fluss.value = Installationsstand.Laedt(0)
                var ende: Installationsstand = Installationsstand.Ruht
                try {
                    durchlaufen(fassung)
                } catch (fehler: IOException) {
                    currentCoroutineContext().ensureActive()
                    ende = Installationsstand.Gescheitert(fehler.message.orEmpty())
                } finally {
                    fluss.value = ende
                }
            }
    }

    fun abbrechen() {
        lauf?.cancel()
    }

    private suspend fun durchlaufen(fassung: Fassung) {
        val apk = laden(fassung.apk) { fluss.value = Installationsstand.Laedt(it) }
        try {
            ablehnung(apk)?.let { throw Aktualisierungsfehler(it) }
            fluss.value = Installationsstand.BeiAndroid
            uebergeben(apk)
        } finally {
            apk.delete()
        }
    }
}
