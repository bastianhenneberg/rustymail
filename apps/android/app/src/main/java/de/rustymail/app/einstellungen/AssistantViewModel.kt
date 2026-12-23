package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.CLAUDE_MODELS
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.kern.targetSentence
import de.rustymail.kern.Assistentfehler
import de.rustymail.kern.Assistentquelle
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.assistantErrorText
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The buttons „Quelle“. Unlike [Assistentquelle] without details: Ollama can be chosen before a model is. */
enum class SourceChoice { OFF, CLAUDE, OLLAMA }

data class AssistantState(
    val loaded: Boolean = false,
    /** What the core has stored. */
    val source: Assistentquelle = Assistentquelle.Aus,
    val choice: SourceChoice = SourceChoice.OFF,
    val claudeModel: String = CLAUDE_MODELS.first().first,
    /** Whether a key is in the vault. The key itself never comes back. */
    val keyStored: Boolean = false,
    val ollamaAddress: String = "",
    /** The core's note on the address, e.g. `http://` to another machine. */
    val ollamaHint: String? = null,
    val ollamaModels: List<String> = emptyList(),
    val fetchingModels: Boolean = false,
    val accounts: List<KontoAnsicht> = emptyList(),
    /** Since when (ms) each account's mails may go to the source; `null`: not. */
    val consent: Map<String, Long?> = emptyMap(),
    /** A sentence after an action: saved, or what went wrong. */
    val feedback: Feedback? = null,
)

data class Feedback(
    val good: Boolean,
    val text: String,
)

/**
 * The page „Assistent“: where the assistant gets its suggestions and which
 * accounts it may read. The core stores everything; the key goes into its
 * vault (Android Keystore) and is gone for the page afterwards.
 *
 * The core's assistant calls that touch SQLite or the vault are synchronous,
 * so they run on [io], never on the main thread.
 */
class AssistantViewModel(
    private val quelle: KernQuelle,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    /** The core's sentence for an error (`assistantErrorText`); tests run without the core. */
    private val errorText: (Assistentfehler) -> String = ::assistantErrorText,
) : ViewModel() {
    private val stateFlow = MutableStateFlow(AssistantState())
    val state: StateFlow<AssistantState> = stateFlow.asStateFlow()

    init {
        call { kern -> read(kern) }
    }

    fun choose(choice: SourceChoice) {
        stateFlow.update { it.copy(choice = choice, feedback = null) }
        when (choice) {
            SourceChoice.OFF -> save(Assistentquelle.Aus)

            SourceChoice.CLAUDE -> save(Assistentquelle.Anthropic(stateFlow.value.claudeModel))

            // Saved once a model is chosen: Ollama without one cannot answer.
            SourceChoice.OLLAMA -> Unit
        }
    }

    fun claudeModel(model: String) {
        stateFlow.update { it.copy(claudeModel = model) }
        save(Assistentquelle.Anthropic(model))
    }

    fun storeKey(key: String) =
        call { kern ->
            kern.assistentSchluesselSetzen(key)
            stateFlow.update { it.copy(keyStored = true, feedback = Feedback(true, "API-Schlüssel gespeichert.")) }
        }

    fun removeKey() =
        call { kern ->
            kern.assistentSchluesselLoeschen()
            stateFlow.update { it.copy(keyStored = false, feedback = Feedback(true, "API-Schlüssel entfernt.")) }
        }

    /** While typing: the core's note on the address. Nothing goes out. */
    fun ollamaAddress(address: String) {
        stateFlow.update { it.copy(ollamaAddress = address, ollamaModels = emptyList()) }
        call { kern ->
            val checked =
                try {
                    kern.assistentOllamaPruefen(address).hinweis
                } catch (_: Assistentfehler) {
                    // Not an address yet; „Modelle abrufen“ says so.
                    null
                }
            stateFlow.update { if (it.ollamaAddress == address) it.copy(ollamaHint = checked) else it }
        }
    }

    /** Asks the Ollama at the address for its models (`/api/tags`). Loads nothing. */
    fun fetchModels() {
        val address = stateFlow.value.ollamaAddress
        stateFlow.update { it.copy(fetchingModels = true, feedback = null) }
        call(after = { stateFlow.update { it.copy(fetchingModels = false) } }) { kern ->
            val models = kern.assistentOllamaModelle(address)
            stateFlow.update {
                it.copy(
                    ollamaModels = models,
                    feedback = if (models.isEmpty()) Feedback(false, "Dieses Ollama hat keine Modelle.") else null,
                )
            }
        }
    }

    fun ollamaModel(model: String) = save(Assistentquelle.Ollama(stateFlow.value.ollamaAddress.trim(), model))

    fun consent(
        kontoId: String,
        on: Boolean,
    ) = call { kern ->
        val since = kern.assistentEinwilligen(kontoId, on)
        stateFlow.update { it.copy(consent = it.consent + (kontoId to since), feedback = null) }
    }

    /** Saves the source. Another target resets every account's consent in the core; then the page says so. */
    private fun save(source: Assistentquelle) =
        call { kern ->
            val before =
                stateFlow.value.consent.values
                    .any { it != null }
            val saved = kern.assistentEinstellen(source)
            read(kern)
            val reset =
                before &&
                    stateFlow.value.consent.values
                        .none { it != null }
            stateFlow.update { it.copy(feedback = Feedback(true, savedSentence(saved, reset))) }
        }

    private suspend fun read(kern: KernInterface) {
        val source = kern.assistentEinstellung()
        val accounts = kern.konten()
        val consent = accounts.associate { it.id to kern.assistentEinwilligung(it.id) }
        val keyStored = kern.assistentSchluesselVorhanden()
        // The note on a stored address, as while typing.
        val hint = (source as? Assistentquelle.Ollama)?.let { kern.assistentOllamaPruefen(it.adresse).hinweis }
        stateFlow.update { state ->
            val withSource =
                when (source) {
                    is Assistentquelle.Anthropic -> {
                        state
                            .copy(choice = SourceChoice.CLAUDE, claudeModel = source.modell)
                    }

                    is Assistentquelle.Ollama -> {
                        state.copy(choice = SourceChoice.OLLAMA, ollamaAddress = source.adresse, ollamaHint = hint)
                    }

                    // Ollama chosen but not saved yet stays chosen.
                    else -> {
                        if (state.choice == SourceChoice.OLLAMA) state else state.copy(choice = SourceChoice.OFF)
                    }
                }
            withSource.copy(
                loaded = true,
                source = source,
                accounts = accounts,
                consent = consent,
                keyStored = keyStored,
            )
        }
    }

    /** One call to the core on [io]; its error becomes the page's feedback. */
    private fun call(
        after: () -> Unit = {},
        work: suspend (KernInterface) -> Unit,
    ) {
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                withContext(io) { work(kern) }
            } catch (fehler: Assistentfehler) {
                stateFlow.update { it.copy(feedback = Feedback(false, errorText(fehler))) }
            } catch (fehler: Fehler) {
                stateFlow.update { it.copy(feedback = Feedback(false, fehler.alsMeldung())) }
            } finally {
                after()
            }
        }
    }
}

/** What stands below after saving a source. */
internal fun savedSentence(
    source: Assistentquelle,
    reset: Boolean,
): String {
    val sentence = targetSentence(source)?.let { "Gespeichert. $it" } ?: "Der Assistent ist aus."
    return if (reset) "$sentence Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein." else sentence
}
