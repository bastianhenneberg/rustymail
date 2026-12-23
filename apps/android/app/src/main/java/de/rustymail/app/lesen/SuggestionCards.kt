package de.rustymail.app.lesen

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import de.rustymail.app.R

/** The suggested reply as long as it is not open as a reply. */
@Composable
internal fun ReplyCard(
    reply: Suggestion,
    actions: SuggestionActions,
    toSettings: () -> Unit,
) = SuggestionCard(reply, stringResource(R.string.reply_suggestion), actions::closeReply, toSettings) {
    if (reply is Suggestion.Reply) {
        Text(stringResource(R.string.reply_suggestion_ready), style = MaterialTheme.typography.bodyMedium)
        Button(onClick = actions::openReply) { Text(stringResource(R.string.open_as_reply)) }
    }
}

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
