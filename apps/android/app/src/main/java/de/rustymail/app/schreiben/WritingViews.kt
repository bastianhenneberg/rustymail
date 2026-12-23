package de.rustymail.app.schreiben

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.lesen.NoticeBody
import de.rustymail.app.ui.Symbole
import de.rustymail.core.DiffKind
import de.rustymail.core.DiffPiece
import de.rustymail.core.Tone

private val TONES =
    listOf(
        Tone.SHORTER to R.string.tone_shorter,
        Tone.FRIENDLIER to R.string.tone_friendlier,
        Tone.MORE_FORMAL to R.string.tone_more_formal,
        Tone.MORE_CASUAL to R.string.tone_more_casual,
        Tone.CLEARER to R.string.tone_clearer,
    )

/** The entries, in the toolbar's menu and in the form's. */
@Composable
internal fun WritingItems(
    actions: WritingActions,
    chosen: () -> Unit,
) {
    DropdownMenuItem(
        text = { Text(stringResource(R.string.proofread)) },
        leadingIcon = { Icon(Symbole.Sparkles, contentDescription = null) },
        onClick = {
            chosen()
            actions.proofread()
        },
    )
    Text(
        stringResource(R.string.rephrase_how),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { heading() },
    )
    for ((tone, name) in TONES) {
        DropdownMenuItem(
            text = { Text(stringResource(name)) },
            leadingIcon = {},
            onClick = {
                chosen()
                actions.rephrase(tone)
            },
        )
    }
}

/** First in the toolbar above the keyboard. */
@Composable
internal fun WritingButton(actions: WritingActions) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) {
            Icon(
                Symbole.Sparkles,
                contentDescription = stringResource(R.string.assistant),
                tint = MaterialTheme.colorScheme.primary,
            )
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            WritingItems(actions) { open = false }
        }
    }
}

/** Above a suggested reply: from whom, and what is still to fill in. */
@Composable
internal fun SuggestionLabel(
    origin: String,
    gaps: List<String>,
    close: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        color = colors.secondaryContainer,
        contentColor = colors.onSecondaryContainer,
        shape = MaterialTheme.shapes.medium,
        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
    ) {
        Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                Text(stringResource(R.string.suggestion_check, origin), style = MaterialTheme.typography.labelLarge)
                if (gaps.isNotEmpty()) {
                    Text(
                        pluralStringResource(
                            R.plurals.gaps_to_fill,
                            gaps.size,
                            gaps.size.toLong(),
                            gaps.joinToString(" "),
                        ),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            IconButton(onClick = close) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.close))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun WritingSheet(
    panel: WritingPanel,
    actions: WritingActions,
) {
    ModalBottomSheet(
        onDismissRequest = actions::closeWriting,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        WritingPanelBody(panel, actions)
    }
}

/** The text rolls, the buttons stay. */
@Composable
internal fun WritingPanelBody(
    panel: WritingPanel,
    actions: WritingActions,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .padding(start = 24.dp, end = 24.dp, bottom = 16.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when (panel) {
                is WritingPanel.Running -> {
                    Text(panel.sentence)
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }

                is WritingPanel.Preview -> {
                    PreviewBody(panel)
                }

                is WritingPanel.Trouble -> {
                    NoticeBody(panel.notice, actions::assistantSettings)
                }

                is WritingPanel.Note -> {
                    Text(panel.text)
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(top = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
        ) {
            when (panel) {
                is WritingPanel.Preview -> {
                    TextButton(onClick = actions::closeWriting) { Text(stringResource(R.string.discard)) }
                    Button(onClick = actions::adoptRevision) { Text(stringResource(R.string.apply)) }
                }

                is WritingPanel.Running -> {
                    TextButton(onClick = actions::closeWriting) { Text(stringResource(R.string.cancel)) }
                }

                is WritingPanel.Trouble, is WritingPanel.Note -> {
                    TextButton(onClick = actions::closeWriting) { Text(stringResource(R.string.close)) }
                }
            }
        }
    }
}

@Composable
private fun PreviewBody(preview: WritingPanel.Preview) {
    val type = MaterialTheme.typography
    Text(
        stringResource(if (preview.rephrased) R.string.rephrase else R.string.proofread),
        style = type.titleMedium,
        modifier = Modifier.semantics { heading() },
    )
    Text(stringResource(R.string.suggestion_check, preview.origin), style = type.bodySmall)
    if (preview.lost > 0) {
        Text(
            pluralStringResource(R.plurals.formatting_lost, preview.lost, preview.lost.toLong()),
            style = type.bodyMedium,
            color = MaterialTheme.colorScheme.error,
        )
    }
    if (preview.rephrased) {
        for ((name, text) in listOf(R.string.text_before to preview.old, R.string.text_after to preview.new)) {
            Column {
                Text(stringResource(name), style = type.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(text, style = type.bodyLarge)
            }
        }
    } else {
        Text(
            compared(preview.pieces, MaterialTheme.colorScheme.error, addedColor()),
            style = type.bodyLarge,
        )
    }
}

/** Green on both grounds; the theme's own success colour is not green in every scheme. */
@Composable
private fun addedColor(): Color =
    if (MaterialTheme.colorScheme.surface.luminance() < HALF) ADDED_ON_DARK else ADDED_ON_LIGHT

private const val HALF = 0.5f
private val ADDED_ON_LIGHT = Color(0xFF3F6B1F)
private val ADDED_ON_DARK = Color(0xFF98C379)

/** Removed red and struck through, added green and underlined: not by colour alone. */
internal fun compared(
    pieces: List<DiffPiece>,
    removed: Color,
    added: Color,
) = buildAnnotatedString {
    for (piece in pieces) {
        when (piece.kind) {
            DiffKind.SAME -> {
                append(piece.text)
            }

            DiffKind.REMOVED -> {
                withStyle(SpanStyle(color = removed, textDecoration = TextDecoration.LineThrough)) {
                    append(piece.text)
                }
            }

            DiffKind.ADDED -> {
                withStyle(SpanStyle(color = added, textDecoration = TextDecoration.Underline)) { append(piece.text) }
            }
        }
    }
}
