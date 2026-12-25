package de.rustymail.app.lesen

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import de.rustymail.app.R

/** The suggested reply as long as it is not open as a reply. */
@Composable
internal fun ReplyCard(
    reply: Suggestion,
    actions: SuggestionActions,
    toSettings: () -> Unit,
) = SuggestionCard(reply, stringResource(R.string.reply_suggestion), actions::closeReply, toSettings) {
    if (reply is Suggestion.Reply) {
        val free = reply.revising == null
        Text(
            reply.text,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.alpha(if (free) 1f else BEING_REVISED),
        )
        if (reply.instructions.isNotEmpty()) {
            Text(
                stringResource(R.string.revised_by, reply.instructions.joinToString(" · ")),
                style = MaterialTheme.typography.bodySmall,
            )
        }
        reply.revising?.let {
            Text(it, style = MaterialTheme.typography.bodyMedium)
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        reply.problem?.let { NoticeBody(it, toSettings) }
        ReviseField(reply, free, actions::reviseReply)
        Button(onClick = actions::openReply, enabled = free) { Text(stringResource(R.string.open_as_reply)) }
        Text(stringResource(R.string.reply_suggestion_ready), style = MaterialTheme.typography.bodySmall)
    }
}

/** What should be different. Empty again once it is worked in; after an error it stays. */
@Composable
private fun ReviseField(
    reply: Suggestion.Reply,
    free: Boolean,
    revise: (String) -> Unit,
) {
    var instruction by rememberSaveable(reply.answered, reply.instructions) { mutableStateOf("") }
    val send = { if (instruction.isNotBlank()) revise(instruction) }
    OutlinedTextField(
        value = instruction,
        onValueChange = { instruction = it },
        enabled = free,
        // Too long for a label: above the frame it would run into the suggestion.
        placeholder = { Text(stringResource(R.string.revise_reply_placeholder)) },
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
        keyboardActions = KeyboardActions(onSend = { send() }),
        maxLines = 4,
        modifier = Modifier.fillMaxWidth(),
    )
    OutlinedButton(onClick = send, enabled = free && instruction.isNotBlank()) {
        Text(stringResource(R.string.revise_reply))
    }
}

/** The old text while a new one is written. */
private const val BEING_REVISED = 0.5f

/** The suggested folder. Only the tap on the button moves the conversation. */
@Composable
internal fun FolderCard(
    folder: Suggestion,
    actions: SuggestionActions,
    toSettings: () -> Unit,
) = SuggestionCard(folder, stringResource(R.string.folder_suggestion), actions::closeFolder, toSettings) {
    when (folder) {
        is Suggestion.Folder -> {
            Button(onClick = { actions.moveToSuggested(folder) }) {
                Text(stringResource(R.string.move_to_folder_named, folder.name))
            }
        }

        is Suggestion.NoFolder -> {
            Text(stringResource(R.string.no_fitting_folder), style = MaterialTheme.typography.bodyLarge)
        }

        else -> {}
    }
}

@Composable
private fun SuggestionCard(
    suggestion: Suggestion,
    name: String,
    close: () -> Unit,
    toSettings: () -> Unit,
    result: @Composable () -> Unit,
) {
    val notice = (suggestion as? Suggestion.Trouble)?.notice
    val origin =
        when (suggestion) {
            is Suggestion.Reply -> suggestion.origin
            is Suggestion.Folder -> suggestion.origin
            is Suggestion.NoFolder -> suggestion.origin
            else -> null
        }
    AssistantCard(name, failed = notice is Summary.Failed, close) {
        origin?.let { Text(stringResource(R.string.suggestion_check, it), style = MaterialTheme.typography.bodySmall) }
        if (suggestion is Suggestion.Running) {
            Text(suggestion.sentence, style = MaterialTheme.typography.bodyMedium)
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        notice?.let { NoticeBody(it, toSettings) }
        result()
    }
}

/** An error or a hint, with the way into the settings where they help. */
@Composable
internal fun NoticeBody(
    notice: Summary,
    toSettings: () -> Unit,
) {
    val (text, settings) =
        when (notice) {
            is Summary.Failed -> notice.text to notice.toSettings
            is Summary.Hint -> notice.text to true
            is Summary.Done, is Summary.Running -> return
        }
    Text(text, style = MaterialTheme.typography.bodyMedium)
    if (settings) TextButton(onClick = toSettings) { Text(stringResource(R.string.to_settings)) }
}
