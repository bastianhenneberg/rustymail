package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.ComposeKind
import de.rustymail.core.CoreException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Reply, reply to all or forward straight from the list. */
interface ReplyActions {
    fun answer(
        threadId: String,
        kind: ComposeKind,
    )
}

/** Finds the message an answer from the list refers to: the last one of the conversation, as on iOS. */
class ListReply(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val texts: Texts,
) {
    fun target(
        threadId: String,
        found: (accountId: String, messageId: String) -> Unit,
    ) {
        val state = zustandFluss.value
        val folderId = state.ordnerId ?: return
        val accountId = state.kontoId ?: return
        bereich.launch {
            try {
                quelle
                    .kern()
                    .thread(folderId, threadId)
                    .lastOrNull()
                    ?.let { found(accountId, it.id) }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
            }
        }
    }
}
