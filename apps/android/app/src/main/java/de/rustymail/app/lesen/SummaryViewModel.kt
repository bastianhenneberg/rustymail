package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.kern.origin
import de.rustymail.kern.Assistentfehler
import de.rustymail.kern.Assistentquelle
import de.rustymail.kern.Assistentstand
import de.rustymail.kern.Fehler
import de.rustymail.kern.assistantErrorText
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the conversation shows of the assistant. */
sealed interface Summary {
    /** Asked; [ollama]: the model may have to be loaded first. */
    data class Running(
        val origin: String,
        val ollama: Boolean,
    ) : Summary

    /** A suggestion, marked as one, with who wrote it. */
    data class Done(
        val text: String,
        val origin: String,
    ) : Summary

    /** [toSettings]: the settings can fix it. */
    data class Failed(
        val text: String,
        val toSettings: Boolean,
    ) : Summary

    /** Not an error but a setting: this account has not agreed. Nothing went out. */
    data class Hint(
        val text: String,
    ) : Summary
}

data class SummaryState(
    /** A source is chosen: „Zusammenfassen“ is offered. */
    val available: Boolean = false,
    val shown: Summary? = null,
)

/**
 * „Zusammenfassen“ in a conversation (#11776, as the desktop's #11762): only on
 * request, only for an account that agreed — the core checks that and sends
 * nothing otherwise. The summary lives in the core's memory only; reopening
 * the conversation shows it again until it is closed.
 */
class SummaryViewModel(
    private val quelle: KernQuelle,
    private val ort: Gespraechsort,
    /** The core's settings calls are synchronous (SQLite): not on the main thread. */
    private val io: CoroutineDispatcher = Dispatchers.IO,
    /** The core's sentence for an error; tests run without the core. */
    private val errorText: (Assistentfehler) -> String = ::assistantErrorText,
) : ViewModel() {
    private val stateFlow = MutableStateFlow(SummaryState())
    val state: StateFlow<SummaryState> = stateFlow.asStateFlow()
    private var source: Assistentquelle = Assistentquelle.Aus

    init {
        refresh()
    }

    /** Reads the source again, e.g. back from the settings. */
    fun refresh() {
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                val (chosen, lage) =
                    withContext(io) {
                        kern.assistentEinstellung() to kern.assistentLage(ort.ordnerId, ort.threadId)
                    }
                source = chosen
                val known =
                    when (val stand = lage.zusammenfassung) {
                        is Assistentstand.Zusammenfassung -> Summary.Done(stand.text, origin(chosen).orEmpty())
                        is Assistentstand.Fehler -> Summary.Failed(stand.meldung, toSettings = false)
                        else -> null
                    }
                stateFlow.update { state ->
                    state.copy(available = origin(chosen) != null, shown = state.shown ?: known)
                }
            } catch (_: Assistentfehler) {
                // Without a readable setting there is no button; the conversation reads as before.
            } catch (_: Fehler) {
                // Likewise.
            }
        }
    }

    fun summarize() {
        val from = origin(source) ?: return
        stateFlow.update { it.copy(shown = Summary.Running(from, source is Assistentquelle.Ollama)) }
        viewModelScope.launch {
            val shown =
                try {
                    Summary.Done(quelle.kern().assistentZusammenfassen(ort.ordnerId, ort.threadId), from)
                } catch (fehler: Assistentfehler) {
                    display(fehler, errorText)
                } catch (fehler: Fehler) {
                    Summary.Failed(fehler.alsMeldung(), toSettings = false)
                }
            stateFlow.update { it.copy(shown = shown) }
        }
    }

    /** Closes the suggestion; the core forgets it too. */
    fun close() {
        stateFlow.update { it.copy(shown = null) }
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                withContext(io) { kern.assistentLageVergessen(ort.ordnerId, ort.threadId) }
            } catch (_: Assistentfehler) {
                // Then it comes back when the conversation opens again; nothing is lost.
            } catch (_: Fehler) {
                // Likewise.
            }
        }
    }
}

/**
 * An error of the core as the conversation shows it, and whether the settings
 * help. The core's sentences are German already and hold neither key nor mail;
 * here only what a person can do is added (as the desktop's `fehler_anzeige`).
 */
internal fun display(
    fehler: Assistentfehler,
    errorText: (Assistentfehler) -> String,
): Summary =
    when (fehler) {
        is Assistentfehler.KeineEinwilligung -> {
            Summary.Hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.")
        }

        is Assistentfehler.KeinSchluessel -> {
            Summary.Failed("Für Claude ist noch kein API-Schlüssel hinterlegt.", toSettings = true)
        }

        is Assistentfehler.SchluesselAbgelehnt -> {
            Summary.Failed(
                "Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder neu eintragen.",
                toSettings = true,
            )
        }

        is Assistentfehler.ZuVieleAnfragen -> {
            Summary.Failed(
                fehler.erneutInS?.let { "Zu viele Anfragen an das Modell. Bitte in etwa $it Sekunden noch einmal." }
                    ?: errorText(fehler),
                toSettings = false,
            )
        }

        is Assistentfehler.Aus,
        is Assistentfehler.ModellNichtGefunden,
        is Assistentfehler.OllamaNichtErreichbar,
        is Assistentfehler.ModellNichtGeladen,
        is Assistentfehler.AdresseUngueltig,
        -> {
            Summary.Failed(errorText(fehler), toSettings = true)
        }

        else -> {
            Summary.Failed(errorText(fehler), toSettings = false)
        }
    }
