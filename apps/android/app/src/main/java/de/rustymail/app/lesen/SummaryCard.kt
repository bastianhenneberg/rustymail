package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.texts

/**
 * The assistant's suggestion above the timeline, not a link on it. Clearly
 * marked as a suggestion, with who wrote it, closable. Errors read as a German
 * sentence; where the settings help, a way there.
 */
@Composable
internal fun SummaryCard(
    summary: Summary,
    close: () -> Unit,
    toSettings: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val failed = summary is Summary.Failed
    Surface(
        color = if (failed) colors.errorContainer else colors.secondaryContainer,
        contentColor = if (failed) colors.onErrorContainer else colors.onSecondaryContainer,
        shape = MaterialTheme.shapes.medium,
        modifier =
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(Modifier.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(label(summary), style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                IconButton(onClick = close) {
                    Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.close))
                }
            }
            Column(Modifier.padding(end = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SummaryBody(summary, toSettings)
            }
        }
    }
}

@Composable
private fun SummaryBody(
    summary: Summary,
    toSettings: () -> Unit,
) {
    when (summary) {
        is Summary.Running -> {
            Text(runningSentence(texts(), summary), style = MaterialTheme.typography.bodyMedium)
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }

        is Summary.Done -> {
            Text(summary.text, style = MaterialTheme.typography.bodyLarge)
        }

        is Summary.Failed -> {
            Text(summary.text, style = MaterialTheme.typography.bodyMedium)
            if (summary.toSettings) TextButton(onClick = toSettings) { Text(stringResource(R.string.to_settings)) }
        }

        is Summary.Hint -> {
            Text(summary.text, style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = toSettings) { Text(stringResource(R.string.to_settings)) }
        }
    }
}

/** „Vorschlag · von Claude“: what it is, and from whom. */
@Composable
private fun label(summary: Summary): String =
    when (summary) {
        is Summary.Done -> stringResource(R.string.summary_suggestion_origin, summary.origin)
        is Summary.Running -> stringResource(R.string.summary)
        is Summary.Failed -> stringResource(R.string.summary_not_possible)
        is Summary.Hint -> stringResource(R.string.assistant)
    }

/**
 * Honest about Ollama: a model that exists but is not loaded is loaded by
 * Ollama on the first call, and RustyMail does not ask whether it is.
 */
internal fun runningSentence(
    texts: Texts,
    running: Summary.Running,
): String = texts.get(if (running.ollama) R.string.summarizing_ollama else R.string.summarizing, running.who)
