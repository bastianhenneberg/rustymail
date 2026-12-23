package de.rustymail.app.schreiben

import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.origin
import de.rustymail.app.lesen.Summary
import de.rustymail.app.lesen.display
import de.rustymail.app.lesen.runningSentence
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.app.ui.Texts
import de.rustymail.core.AssistantException
import de.rustymail.core.ComposeDocument
import de.rustymail.core.CoreException
import de.rustymail.core.DiffPiece
import de.rustymail.core.DocumentRange
import de.rustymail.core.OwnText
import de.rustymail.core.Tone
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

/** The draft as the assistant sees it: formatted or plain, always a document. */
interface WritingDraft {
    /** `null` as long as the draft is not there. */
    val accountId: String?

    fun document(): ComposeDocument

    /** What is selected; `null` for the whole own text. */
    fun selection(): DocumentRange?

    /** Puts the revised document in, as one step that can be undone. */
    fun replace(document: ComposeDocument)
}

/** What the sheet shows. */
sealed interface WritingPanel {
    data class Running(
        val sentence: String,
    ) : WritingPanel

    /** Nothing is changed yet; only „Übernehmen“ does that. */
    data class Preview(
        /** Rephrased: old and new one below the other. Proofread: in the running text. */
        val rephrased: Boolean,
        val origin: String,
        val old: String,
        val new: String,
        val pieces: List<DiffPiece>,
        /** In how many places formatting is lost. */
        val lost: Int,
        val selection: DocumentRange?,
    ) : WritingPanel

    /** An error, or that this account has not agreed. */
    data class Trouble(
        val notice: Summary,
    ) : WritingPanel

    /** A plain sentence: nothing found, nothing to do. */
    data class Note(
        val text: String,
    ) : WritingPanel
}

data class WritingState(
    /** A source is chosen: the buttons are there. */
    val available: Boolean = false,
    val panel: WritingPanel? = null,
)

/**
 * „Rechtschreibung“ and „Umformulieren“ in the compose form, as on the
 * desktop (A1): at the push of a button, ending in a preview. Only the own
 * text goes out, never quote or signature. **Nothing here sends a mail**;
 * `AssistantCallSitesTest` holds that fast.
 *
 * One parameter more than detekt allows: the last two exist for the tests.
 */
@Suppress("LongParameterList")
class WritingAssistant(
    private val quelle: KernQuelle,
    private val scope: CoroutineScope,
    private val texts: Texts,
    private val hilfe: Schreibhilfe,
    private val draft: WritingDraft,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val errorText: (AssistantException) -> String = ::assistantErrorText,
) {
    private val stateFlow = MutableStateFlow(WritingState())
    val state: StateFlow<WritingState> = stateFlow.asStateFlow()
    private var job: Job? = null

    /** Reads the source, also again on coming back from the settings. */
    fun refresh() {
        scope.launch {
            val source =
                try {
                    val kern = quelle.kern()
                    withContext(io) { kern.assistantSetting() }
                } catch (_: AssistantException) {
                    return@launch
                } catch (_: CoreException) {
                    return@launch
                }
            stateFlow.update { it.copy(available = origin(texts, source) != null) }
        }
    }

    fun proofread() = start(tone = null)

    fun rephrase(tone: Tone) = start(tone)

    /** Closes the sheet; an answer still on its way is dropped. */
    fun close() {
        job?.cancel()
        show(null)
    }

    private fun start(tone: Tone?) {
        val accountId = draft.accountId ?: return
        job?.cancel()
        val selection = draft.selection()
        when (val own = hilfe.ownText(draft.document(), selection)) {
            is OwnText.Nothing -> show(note(R.string.no_own_text_yet))
            is OwnText.NotOwn -> show(note(R.string.selection_not_own_text))
            is OwnText.Found -> job = scope.launch { show(answer(accountId, own.text, selection, tone)) }
        }
    }

    private suspend fun answer(
        accountId: String,
        old: String,
        selection: DocumentRange?,
        tone: Tone?,
    ): WritingPanel? =
        try {
            val kern = quelle.kern()
            val source = withContext(io) { kern.assistantSetting() }
            val origin = origin(texts, source)
            if (origin == null) {
                null
            } else {
                val sentence = if (tone == null) R.string.proofreading else R.string.rephrasing
                show(WritingPanel.Running(runningSentence(texts, sentence, source)))
                val new =
                    if (tone == null) {
                        kern.assistantProofread(accountId, old)
                    } else {
                        kern.assistantRephrase(accountId, old, tone)
                    }
                preview(old, new, selection, origin, rephrased = tone != null)
            }
        } catch (error: AssistantException.TooLong) {
            // About the own text here, not about a conversation.
            val sentence = texts.get(R.string.own_text_too_long, error.chars.toLong(), error.limit.toLong())
            WritingPanel.Trouble(Summary.Failed(sentence, toSettings = false))
        } catch (error: AssistantException) {
            WritingPanel.Trouble(display(texts, error, errorText))
        } catch (error: CoreException) {
            WritingPanel.Trouble(Summary.Failed(texts.coreError(error), toSettings = false))
        }

    private fun preview(
        old: String,
        new: String,
        selection: DocumentRange?,
        origin: String,
        rephrased: Boolean,
    ): WritingPanel {
        val revised = hilfe.reviseDocument(draft.document(), selection, old, new)
        return when {
            new == old -> {
                note(if (rephrased) R.string.nothing_rephrased else R.string.no_mistakes_found)
            }

            revised == null -> {
                note(R.string.text_changed_since)
            }

            else -> {
                val pieces = hilfe.textDiff(old, new)
                WritingPanel.Preview(rephrased, origin, old, new, pieces, revised.lost.toInt(), selection)
            }
        }
    }

    /** „Übernehmen“: the only place where a revision gets into the text. */
    fun adopt() {
        val preview = stateFlow.value.panel as? WritingPanel.Preview ?: return
        val revised = hilfe.reviseDocument(draft.document(), preview.selection, preview.old, preview.new)
        if (revised == null) {
            show(note(R.string.text_changed_since))
        } else {
            draft.replace(revised.document)
            show(null)
        }
    }

    private fun note(sentence: Int) = WritingPanel.Note(texts.get(sentence))

    private fun show(panel: WritingPanel?) = stateFlow.update { it.copy(panel = panel) }
}
