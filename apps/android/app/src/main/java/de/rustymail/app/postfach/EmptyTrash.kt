package de.rustymail.app.postfach

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.EmptiedTrash
import de.rustymail.core.Event
import de.rustymail.core.ListFilter
import de.rustymail.core.TrashContents
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Where „Papierkorb leeren“ stands (#12027). */
sealed interface TrashStep {
    data object Idle : TrashStep

    /** The server is being asked how many there are. */
    data class Counting(
        val folderId: String,
    ) : TrashStep

    /** Exactly these go when the person confirms, not what arrives later. */
    data class Asking(
        val contents: TrashContents,
    ) : TrashStep

    data class Running(
        val folderId: String,
        val done: UInt,
        val total: UInt,
    ) : TrashStep

    val busy: Boolean get() = this is Counting || this is Running

    /** Another folder: a question nobody expects any more goes, work goes on. */
    fun folderLeft(): TrashStep = if (busy) this else Idle
}

/** The folder shown is the trash of its account. */
internal val PostfachZustand.showsTrash: Boolean get() = ordnerId != null && ordnerId == trashFolder?.id

/** Empties the trash at the server, through the core; the list follows the core's events. */
class EmptyTrash(
    private val state: MutableStateFlow<PostfachZustand>,
    private val source: KernQuelle,
    private val scope: CoroutineScope,
    private val texts: Texts,
    private val reload: suspend () -> Unit,
) {
    /** The button: counts at the server, then the question comes up. */
    fun ask() {
        val before = state.value
        val folderId = before.ordnerId ?: return
        if (!before.showsTrash || before.trashStep.busy) return
        state.update { it.copy(trashStep = TrashStep.Counting(folderId)) }
        scope.launch {
            try {
                val contents = source.kern().trashContents(folderId)
                state.update {
                    when {
                        // Another folder is on the screen by now.
                        it.ordnerId != folderId -> it.copy(trashStep = TrashStep.Idle)

                        contents.count == 0u -> it.said(texts.get(R.string.trash_already_empty))

                        else -> it.copy(trashStep = TrashStep.Asking(contents))
                    }
                }
            } catch (error: CoreException) {
                state.update { it.said(texts.get(R.string.trash_not_emptied, texts.coreError(error))) }
            }
        }
    }

    fun cancel() = state.update { it.copy(trashStep = it.trashStep.folderLeft()) }

    fun confirm() {
        val contents = (state.value.trashStep as? TrashStep.Asking)?.contents ?: return
        val folderId = contents.folderId
        state.update {
            it.copy(
                trashStep = TrashStep.Running(folderId, 0u, contents.count),
                // What was deleted into it a moment ago cannot be brought back any more.
                quittung = it.quittung?.takeIf { receipt -> receipt.verschiebung?.toFolderId != folderId },
            )
        }
        scope.launch {
            val outcome =
                try {
                    outcome(source.kern().emptyTrash(contents))
                } catch (error: CoreException) {
                    texts.get(R.string.trash_not_emptied, texts.coreError(error))
                }
            state.update { it.said(outcome) }
            try {
                reload()
            } catch (error: CoreException) {
                state.update { it.copy(meldung = texts.coreError(error)) }
            }
        }
    }

    fun take(event: Event) {
        if (event !is Event.TrashProgress) return
        state.update {
            val step = it.trashStep
            if (step is TrashStep.Running && step.folderId == event.folderId) {
                it.copy(trashStep = step.copy(done = event.done, total = event.total))
            } else {
                it
            }
        }
    }

    private fun PostfachZustand.said(text: String) = copy(trashStep = TrashStep.Idle, meldung = text)

    private fun outcome(result: EmptiedTrash): String =
        if (result.left == 0u) {
            texts.get(R.string.trash_emptied)
        } else {
            texts.get(
                R.string.trash_not_fully_emptied,
                result.left.toInt(),
                result.total.toInt(),
                result.reason.orEmpty(),
            )
        }
}

/** Above the list of the trash: the button, or how far emptying is. Nothing in an empty trash. */
@Composable
internal fun TrashBar(
    state: PostfachZustand,
    actions: TrashActions,
) {
    if (!state.showsTrash) return
    val step = state.trashStep
    val progress =
        when {
            step is TrashStep.Counting && step.folderId == state.ordnerId -> stringResource(R.string.trash_counting)
            step is TrashStep.Running && step.folderId == state.ordnerId -> emptying(step)
            else -> null
        }
    // A filter can hide everything although there is something.
    val empty = state.zeilen.isEmpty() && state.filter == ListFilter.ALL
    if (progress == null && empty) return
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (progress != null) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            Text(progress, style = MaterialTheme.typography.bodyMedium)
        } else {
            // Only one at a time, also across accounts.
            OutlinedButton(onClick = actions::askEmptyTrash, enabled = !step.busy) {
                Icon(Icons.Filled.Delete, contentDescription = null, modifier = Modifier.size(ButtonDefaults.IconSize))
                Text(stringResource(R.string.empty_trash), Modifier.padding(start = ButtonDefaults.IconSpacing))
            }
        }
    }
    if (step is TrashStep.Asking) EmptyTrashDialog(step.contents.count.toInt(), actions)
}

@Composable
private fun emptying(step: TrashStep.Running): String =
    if (step.done == 0u) {
        stringResource(R.string.trash_emptying)
    } else {
        stringResource(R.string.trash_emptying_progress, step.done.toInt(), step.total.toInt())
    }

@Composable
private fun EmptyTrashDialog(
    count: Int,
    actions: TrashActions,
) {
    AlertDialog(
        onDismissRequest = actions::cancelEmptyTrash,
        title = { Text(pluralStringResource(R.plurals.empty_trash_question, count, count)) },
        text = { Text(stringResource(R.string.empty_trash_warning)) },
        confirmButton = {
            TextButton(
                onClick = actions::confirmEmptyTrash,
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
            ) { Text(stringResource(R.string.delete_permanently)) }
        },
        dismissButton = {
            TextButton(onClick = actions::cancelEmptyTrash) { Text(stringResource(R.string.cancel)) }
        },
    )
}
