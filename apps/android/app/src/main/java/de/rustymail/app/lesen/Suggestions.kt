package de.rustymail.app.lesen

import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.origin
import de.rustymail.app.ui.Texts
import de.rustymail.core.AssistantException
import de.rustymail.core.AssistantSource
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.assistantErrorText
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What a conversation shows of a suggested reply or folder. */
sealed interface Suggestion {
    /** [sentence]: who is doing what. */
    data class Running(
        val sentence: String,
    ) : Suggestion

    /**
     * A reply to the message [answered]. It becomes a draft when a person opens it.
     * [instructions] are worked into [text], oldest first. While a revision runs
     * ([revising]: who is doing what) or has failed ([problem]) the text stays.
     */
    data class Reply(
        val text: String,
        val origin: String,
        val answered: String,
        val instructions: List<String> = emptyList(),
        val revising: String? = null,
        val problem: Summary? = null,
    ) : Suggestion

    /** [name] is the folder's whole path. */
    data class Folder(
        val folderId: String,
        val name: String,
        val origin: String,
    ) : Suggestion

    data class NoFolder(
        val origin: String,
    ) : Suggestion

    /** An error, or that this account has not agreed ([Summary.Failed], [Summary.Hint]). */
    data class Trouble(
        val notice: Summary,
    ) : Suggestion
}

data class ConversationSuggestions(
    val reply: Suggestion? = null,
    val folder: Suggestion? = null,
)

/** A reply on its way into the compose form that opens for it. */
data class SuggestedReply(
    val text: String,
    val origin: String,
)

/**
 * Takes a reply from the conversation to the compose form. Not in the route:
 * Navigation saves routes as text, and a suggestion lives in memory only.
 */
class ReplyHandover {
    private var waiting: Pair<String, SuggestedReply>? = null

    fun put(reply: Suggestion.Reply) {
        waiting = reply.answered to SuggestedReply(reply.text, reply.origin)
    }

    /** Once, for the form that answers [messageId]. */
    fun take(messageId: String?): SuggestedReply? {
        val reply = waiting?.takeIf { it.first == messageId } ?: return null
        waiting = null
        return reply.second
    }
}

/**
 * „Antwort vorschlagen“ and „Ordner vorschlagen“, as on the desktop (A1, A2).
 * Lives as long as the app, not the screen: who leaves the conversation finds
 * the card there on coming back. Only the core's memory and this one hold it.
 *
 * Nothing here sends or moves; `AssistantCallSitesTest` holds that fast.
 */
class Suggestions(
    private val quelle: KernQuelle,
    private val scope: CoroutineScope,
    private val texts: Texts,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val errorText: (AssistantException) -> String = ::assistantErrorText,
) {
    private val stateFlow = MutableStateFlow(emptyMap<Gespraechsort, ConversationSuggestions>())
    val state: StateFlow<Map<Gespraechsort, ConversationSuggestions>> = stateFlow.asStateFlow()

    private val replyJobs = HashMap<Gespraechsort, Job>()
    private val folderJobs = HashMap<Gespraechsort, Job>()

    /**
     * Asks for a reply to [answered], the same message „Antworten“ means
     * ([antwortziel]). The core hands the model the conversation only up to
     * there, so newer mail does not change the answer. The card shows it, to be
     * revised ([reviseReply]) or opened ([openReply]).
     */
    fun suggestReply(
        ort: Gespraechsort,
        answered: String,
    ) {
        val key = place(ort)
        replyJobs.remove(key)?.cancel()
        replyJobs[key] =
            scope.launch {
                val shown =
                    ask(key, R.string.suggesting_reply, ConversationSuggestions::withReply) { kern, origin ->
                        val text = kern.assistantSuggestReply(key.ordnerId, key.threadId, answered, null)
                        Suggestion.Reply(text, origin, answered)
                    }
                change(key) { it.copy(reply = shown) }
            }
    }

    /**
     * „Ändern“: the model gets the text so far and every instruction of this
     * round. The old text stays until a new one is there.
     */
    fun reviseReply(
        ort: Gespraechsort,
        instruction: String,
    ) {
        val key = place(ort)
        val before = stateFlow.value[key]?.reply as? Suggestion.Reply ?: return
        val new = instruction.trim()
        if (new.isEmpty() || before.revising != null) return
        replyJobs.remove(key)?.cancel()
        replyJobs[key] =
            scope.launch {
                val shown =
                    ask(key, R.string.revising_reply, { showRevising(before, it) }) { kern, origin ->
                        val all = before.instructions + new
                        val text =
                            kern.assistantReviseReply(key.ordnerId, key.threadId, before.answered, before.text, all)
                        Suggestion.Reply(text, origin, before.answered, all)
                    }
                val next =
                    when (shown) {
                        is Suggestion.Reply -> shown

                        is Suggestion.Trouble -> before.copy(problem = shown.notice)

                        // The source was switched off since.
                        else -> before.copy(problem = display(texts, AssistantException.Off(), errorText))
                    }
                change(key) { it.copy(reply = next) }
            }
    }

    /** „Als Antwort öffnen“: hands the waiting reply over. */
    fun openReply(
        ort: Gespraechsort,
        open: (Suggestion.Reply) -> Unit,
    ) {
        (stateFlow.value[place(ort)]?.reply as? Suggestion.Reply)?.takeIf { it.revising == null }?.let(open)
    }

    fun suggestFolder(ort: Gespraechsort) {
        val key = place(ort)
        folderJobs.remove(key)?.cancel()
        folderJobs[key] =
            scope.launch {
                val shown =
                    ask(key, R.string.suggesting_folder, ConversationSuggestions::withFolder) { kern, origin ->
                        kern
                            .assistantSuggestFolder(key.ordnerId, key.threadId)
                            ?.let { Suggestion.Folder(it.folderId, it.name, origin) } ?: Suggestion.NoFolder(origin)
                    }
                change(key) { it.copy(folder = shown) }
            }
    }

    /** Closed while running: the answer is dropped. */
    fun closeReply(ort: Gespraechsort) {
        replyJobs.remove(place(ort))?.cancel()
        change(place(ort)) { it.copy(reply = null) }
        forget(ort)
    }

    fun closeFolder(ort: Gespraechsort) {
        folderJobs.remove(place(ort))?.cancel()
        change(place(ort)) { it.copy(folder = null) }
        forget(ort)
    }

    private suspend fun ask(
        key: Gespraechsort,
        sentence: Int,
        show: ConversationSuggestions.(Suggestion) -> ConversationSuggestions,
        request: suspend (CoreInterface, origin: String) -> Suggestion,
    ): Suggestion? =
        try {
            val kern = quelle.kern()
            val source = withContext(io) { kern.assistantSetting() }
            val origin = origin(texts, source)
            if (origin == null) {
                null
            } else {
                change(key) { it.show(Suggestion.Running(runningSentence(texts, sentence, source))) }
                request(kern, origin)
            }
        } catch (error: AssistantException) {
            Suggestion.Trouble(notice(error, sentence))
        } catch (error: CoreException) {
            Suggestion.Trouble(Summary.Failed(texts.coreError(error), toSettings = false))
        }

    /** „Too long“ is about all of the round in a revision, not about the conversation alone. */
    private fun notice(
        error: AssistantException,
        sentence: Int,
    ): Summary =
        if (error is AssistantException.TooLong && sentence == R.string.revising_reply) {
            val text = texts.get(R.string.revise_too_long, error.chars.toLong(), error.limit.toLong())
            Summary.Failed(text, toSettings = false)
        } else {
            display(texts, error, errorText)
        }

    private fun change(
        key: Gespraechsort,
        how: (ConversationSuggestions) -> ConversationSuggestions,
    ) = stateFlow.update { all ->
        val new = how(all[key] ?: ConversationSuggestions())
        if (new == ConversationSuggestions()) all - key else all + (key to new)
    }

    private fun forget(ort: Gespraechsort) {
        scope.launch {
            try {
                val kern = quelle.kern()
                withContext(io) { kern.assistantForgetState(ort.ordnerId, ort.threadId) }
            } catch (_: AssistantException) {
                // Only the core's memory; it goes with the app.
            } catch (_: CoreException) {
                // Likewise.
            }
        }
    }
}

/** Whether the conversation was flagged when opened does not matter here. */
private fun place(ort: Gespraechsort) = ort.copy(markiert = false)

private fun ConversationSuggestions.withReply(reply: Suggestion) = copy(reply = reply)

private fun ConversationSuggestions.showRevising(
    before: Suggestion.Reply,
    running: Suggestion,
) = copy(reply = before.copy(revising = (running as? Suggestion.Running)?.sentence, problem = null))

private fun ConversationSuggestions.withFolder(folder: Suggestion) = copy(folder = folder)

/** „{who} schreibt …“, and for Ollama that loading the model may take a while. */
internal fun runningSentence(
    texts: Texts,
    sentence: Int,
    source: AssistantSource,
): String {
    val running = texts.get(sentence, who(source).orEmpty())
    return if (source is AssistantSource.Ollama) "$running ${texts.get(R.string.ollama_may_load_model)}" else running
}
