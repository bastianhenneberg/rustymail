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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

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
                IconButton(onClick = close) { Icon(Icons.Filled.Close, contentDescription = "Schließen") }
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
            Text(runningSentence(summary), style = MaterialTheme.typography.bodyMedium)
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }

        is Summary.Done -> {
            Text(summary.text, style = MaterialTheme.typography.bodyLarge)
        }

        is Summary.Failed -> {
            Text(summary.text, style = MaterialTheme.typography.bodyMedium)
            if (summary.toSettings) TextButton(onClick = toSettings) { Text("Zu den Einstellungen") }
        }

        is Summary.Hint -> {
            Text(summary.text, style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = toSettings) { Text("Zu den Einstellungen") }
        }
    }
}

/** „Vorschlag · von Claude“: what it is, and from whom. */
private fun label(summary: Summary): String =
    when (summary) {
        is Summary.Done -> "Zusammenfassung · Vorschlag ${summary.origin}"
        is Summary.Running -> "Zusammenfassung"
        is Summary.Failed -> "Zusammenfassung nicht möglich"
        is Summary.Hint -> "Assistent"
    }

/**
 * Honest about Ollama: a model that exists but is not loaded is loaded by
 * Ollama on the first call, and RustyMail does not ask whether it is.
 */
internal fun runningSentence(running: Summary.Running): String {
    val who = running.origin.removePrefix("von ")
    return if (running.ollama) {
        "$who fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern."
    } else {
        "$who fasst zusammen …"
    }
}
