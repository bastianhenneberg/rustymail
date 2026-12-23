package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.origin
import de.rustymail.app.ui.Texts
import de.rustymail.core.AssistantException
import de.rustymail.core.AssistantResult
import de.rustymail.core.AssistantSource
import de.rustymail.core.CoreException
import de.rustymail.core.assistantErrorText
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
    /**
     * Asked; [who] is summarizing („Claude“, „Ollama qwen3:8b“), [ollama]: the
     * model may have to be loaded first.
     */
    data class Running(
        val who: String,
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
    private val texts: Texts,
    /** The core's sentence for an error; tests run without the core. */
    private val errorText: (AssistantException) -> String = ::assistantErrorText,
) : ViewModel() {
    private val stateFlow = MutableStateFlow(SummaryState())
    val state: StateFlow<SummaryState> = stateFlow.asStateFlow()
    private var source: AssistantSource = AssistantSource.Off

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
                        kern.assistantSetting() to kern.assistantState(ort.ordnerId, ort.threadId)
                    }
                source = chosen
                val known =
                    when (val stand = lage.summary) {
                        is AssistantResult.Summary -> Summary.Done(stand.text, origin(texts, chosen).orEmpty())
                        is AssistantResult.CoreException -> Summary.Failed(stand.message, toSettings = false)
                        else -> null
                    }
                stateFlow.update { state ->
                    state.copy(available = origin(texts, chosen) != null, shown = state.shown ?: known)
                }
            } catch (_: AssistantException) {
                // Without a readable setting there is no button; the conversation reads as before.
            } catch (_: CoreException) {
                // Likewise.
            }
        }
    }

    fun summarize() {
        val from = origin(texts, source) ?: return
        val who = who(source) ?: return
        stateFlow.update { it.copy(shown = Summary.Running(who, source is AssistantSource.Ollama)) }
        viewModelScope.launch {
            val shown =
                try {
                    Summary.Done(quelle.kern().assistantSummarize(ort.ordnerId, ort.threadId), from)
                } catch (fehler: AssistantException) {
                    display(texts, fehler, errorText)
                } catch (fehler: CoreException) {
                    Summary.Failed(texts.coreError(fehler), toSettings = false)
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
                withContext(io) { kern.assistantForgetState(ort.ordnerId, ort.threadId) }
            } catch (_: AssistantException) {
                // Then it comes back when the conversation opens again; nothing is lost.
            } catch (_: CoreException) {
                // Likewise.
            }
        }
    }
}

/**
 * An error of the core as the conversation shows it, and whether the settings
 * help. The core's sentences follow the app's language and hold neither key nor mail;
 * here only what a person can do is added (as the desktop's `fehler_anzeige`).
 */
internal fun display(
    texts: Texts,
    fehler: AssistantException,
    errorText: (AssistantException) -> String,
): Summary =
    when (fehler) {
        is AssistantException.NoConsent -> {
            Summary.Hint(texts.get(R.string.assistant_not_enabled_nothing_sent))
        }

        is AssistantException.MissingKey -> {
            Summary.Failed(texts.get(R.string.claude_no_api_key), toSettings = true)
        }

        is AssistantException.KeyRejected -> {
            Summary.Failed(
                texts.get(R.string.api_key_rejected_check_settings),
                toSettings = true,
            )
        }

        is AssistantException.TooManyRequests -> {
            Summary.Failed(
                fehler.retryInS?.let {
                    texts.plural(R.plurals.too_many_requests_retry_in, it.toInt(), it.toLong())
                }
                    ?: errorText(fehler),
                toSettings = false,
            )
        }

        is AssistantException.Off,
        is AssistantException.ModelNotFound,
        is AssistantException.OllamaUnreachable,
        is AssistantException.ModelNotLoaded,
        is AssistantException.InvalidAddress,
        -> {
            Summary.Failed(errorText(fehler), toSettings = true)
        }

        else -> {
            Summary.Failed(errorText(fehler), toSettings = false)
        }
    }

/** Who writes the summary, by product name: „Claude“, „Ollama qwen3:8b“. `null`: no source. */
internal fun who(source: AssistantSource): String? =
    when (source) {
        is AssistantSource.Anthropic -> "Claude"
        is AssistantSource.Ollama -> "Ollama ${source.model}"
        is AssistantSource.Off, is AssistantSource.ClaudeSubscription -> null
    }
