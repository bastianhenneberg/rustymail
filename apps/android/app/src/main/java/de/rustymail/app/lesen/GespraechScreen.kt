package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.rustymail.app.R
import de.rustymail.app.postfach.Ordnerwahl
import de.rustymail.app.ui.Meldungsleiste
import de.rustymail.app.ui.SchlummerMenue
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.melden
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.ComposeKind
import de.rustymail.core.FolderInfo
import de.rustymail.core.MessageInfo

@Composable
fun GespraechScreen(
    betreff: String,
    zustand: GespraechZustand,
    aktionen: GespraechAktionen,
    bilder: Bilderquelle,
    look: ReadingLook = ReadingLook(),
) {
    val leiste = remember { SnackbarHostState() }
    val liste = rememberLazyListState()
    var verweis: String? by remember { mutableStateOf(null) }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.melden(meldung)
            aktionen.meldungGezeigt()
        }
    }
    Scaffold(
        topBar = { Kopfleiste(zustand, aktionen, look.summary.available) },
        bottomBar = { antwortziel(zustand.nachrichten, zustand.stapel)?.let { Antwortleiste(it, aktionen) } },
        snackbarHost = { Meldungsleiste(leiste) },
    ) { innen ->
        if (zustand.laedt) LinearProgressIndicator(Modifier.padding(innen).fillMaxWidth())
        val entries = inOrder(eintraege(zustand.nachrichten, zustand.stapel), look.newestFirst)
        val target = scrollTarget(entries)
        ToStart(target, look, liste)
        UpWhenAsked(look, liste)
        LazyColumn(Modifier.padding(innen).fillMaxSize(), state = liste) {
            item(key = "betreff") { Betreff(betreff) }
            assistantCards(look, aktionen)
            itemsIndexed(entries, key = { _, es -> es.kennung }) { stelle, es ->
                val place = { nachricht: MessageInfo? ->
                    RailPlace(
                        first = stelle == 0,
                        last = stelle == entries.lastIndex,
                        avatar = nachricht?.let { look.avatar(it.from) },
                        timeAbove = entries.getOrNull(stelle - 1) is Eintrag.Day,
                    )
                }
                when (es) {
                    is Eintrag.Day -> {
                        val below = entries.getOrNull(stelle + 1) as? Eintrag.Offen
                        DayRow(es, stelle == 0, stelle == entries.lastIndex, below?.nachricht?.sentAt)
                    }

                    is Eintrag.Buendel -> {
                        Buendelzeile(es.anzahl, place(null)) { aktionen.umklappen(Stapel::buendelOeffnen) }
                    }

                    is Eintrag.Zu -> {
                        Zugeklappt(es.nachricht, es.bezug, place(es.nachricht)) {
                            aktionen.umklappen { it.nachrichtUmklappen(es.nachricht.id) }
                        }
                    }

                    is Eintrag.Offen -> {
                        Nachricht(
                            es,
                            zustand,
                            messageTools(aktionen, bilder, look) { verweis = it },
                            place(es.nachricht),
                        )
                    }
                }
            }
        }
    }
    verweis?.let { LinkRueckfrage(it) { verweis = null } }
}

/**
 * Once, when the messages are there: to the first unread, otherwise the newest (after subject and summary).
 * A suggestion that waits here stands at the top and is not rolled past.
 */
@Composable
private fun ToStart(
    target: Int?,
    look: ReadingLook,
    list: LazyListState,
) {
    val waiting = look.suggestions != ConversationSuggestions()
    val above = if (look.summary.shown == null) 1 else 2
    LaunchedEffect(target != null) { if (!waiting) target?.let { list.scrollToItem(it + above) } }
}

/** Asked the assistant: up to where the answer appears. */
@Composable
private fun UpWhenAsked(
    look: ReadingLook,
    list: LazyListState,
) {
    val (reply, folder) = look.suggestions
    for (asked in listOf(
        look.summary.shown is Summary.Running,
        reply is Suggestion.Running,
        folder is Suggestion.Running,
    )) {
        LaunchedEffect(asked) { if (asked) list.animateScrollToItem(0) }
    }
}

private fun LazyListScope.assistantCards(
    look: ReadingLook,
    actions: GespraechAktionen,
) {
    val settings = actions::assistantSettings
    look.summary.shown?.let { item(key = "summary") { SummaryCard(it, actions::closeSummary, settings) } }
    look.suggestions.reply?.let { item(key = "reply") { ReplyCard(it, actions, settings) } }
    look.suggestions.folder?.let { item(key = "folder") { FolderCard(it, actions, settings) } }
}

@Composable
private fun Betreff(text: String) {
    Text(
        text,
        // Subjects of several lines are common; `titleLarge` filled a third of the screen (#12048).
        style = MaterialTheme.typography.titleMedium.copy(fontSize = 18.sp),
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).semantics { heading() },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Kopfleiste(
    zustand: GespraechZustand,
    aktionen: GespraechAktionen,
    assistant: Boolean,
) {
    val markiert = zustand.markiert
    var menue by remember { mutableStateOf(false) }
    var schlummern by remember { mutableStateOf(false) }
    var ordnerWahl by remember { mutableStateOf(false) }
    TopAppBar(
        // Kein Betreff: Neben den Knöpfen blieben ein paar Zeichen. Er steht ganz über den Nachrichten.
        title = {},
        navigationIcon = {
            IconButton(onClick = aktionen::zurueck) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
            }
        },
        actions = {
            IconButton(onClick = aktionen::markieren) {
                Icon(
                    Icons.Filled.Star,
                    contentDescription = stringResource(if (markiert) R.string.unflag else R.string.flag),
                    tint = if (markiert) zusatzfarben.stern else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(onClick = aktionen::archivieren) {
                Icon(Symbole.Archiv, contentDescription = stringResource(R.string.archive))
            }
            IconButton(onClick = aktionen::loeschen) {
                Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.delete))
            }
            Box {
                IconButton(onClick = { schlummern = true }) {
                    Icon(Symbole.Wecker, contentDescription = stringResource(R.string.snooze))
                }
                SchlummerMenue(schlummern, { schlummern = false }, aktionen::schlummern)
            }
            IconButton(onClick = { menue = true }) {
                Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more))
            }
            DropdownMenu(expanded = menue, onDismissRequest = { menue = false }) {
                if (assistant) {
                    AssistantItems(zustand.nachrichten.isNotEmpty(), aktionen) { menue = false }
                    HorizontalDivider()
                }
                MoveItems(zustand.spamFolder, aktionen, { menue = false }) { ordnerWahl = true }
                DropdownMenuItem(text = { Text(stringResource(R.string.mark_unread)) }, onClick = {
                    menue = false
                    aktionen.ungelesen()
                })
            }
        },
    )
    if (ordnerWahl && zustand.filingPlaces.isNotEmpty()) {
        Ordnerwahl(zustand.filingPlaces, { ordnerWahl = false }) {
            aktionen.verschieben(it)
        }
    }
}

/** Out of this folder: to one the person picks, or to [spam] if there is one to go to. */
@Composable
private fun MoveItems(
    spam: FolderInfo?,
    actions: GespraechAktionen,
    chosen: () -> Unit,
    pick: () -> Unit,
) {
    DropdownMenuItem(text = { Text(stringResource(R.string.move_ellipsis)) }, onClick = {
        chosen()
        actions.ordnerHolen()
        pick()
    })
    if (spam != null) {
        DropdownMenuItem(text = { Text(stringResource(R.string.mark_spam)) }, onClick = {
            chosen()
            actions.verschieben(spam.id)
        })
    }
}

/** What the assistant can do with this conversation; only with a source. */
@Composable
private fun AssistantItems(
    answerable: Boolean,
    actions: GespraechAktionen,
    chosen: () -> Unit,
) {
    @Composable
    fun entry(
        name: String,
        enabled: Boolean = true,
        act: () -> Unit,
    ) = DropdownMenuItem(
        text = { Text(name) },
        leadingIcon = { Icon(Symbole.Sparkles, contentDescription = null) },
        enabled = enabled,
        onClick = {
            chosen()
            act()
        },
    )
    entry(stringResource(R.string.summarize), act = actions::summarize)
    entry(
        stringResource(R.string.suggest_reply),
        enabled = answerable,
        act = actions::suggestReply,
    )
    entry(stringResource(R.string.suggest_folder), act = actions::suggestFolder)
}

/** Antworten, allen antworten, weiterleiten — auf die letzte offene Nachricht ([antwortziel]). */
@Composable
private fun Antwortleiste(
    ziel: MessageInfo,
    aktionen: GespraechAktionen,
) {
    BottomAppBar {
        Antwortknopf(stringResource(R.string.reply), Symbole.Antworten) { aktionen.schreiben(ComposeKind.REPLY, ziel) }
        Antwortknopf(stringResource(R.string.reply_all), Symbole.AllenAntworten) {
            aktionen.schreiben(ComposeKind.REPLY_ALL, ziel)
        }
        Antwortknopf(stringResource(R.string.forward), Symbole.Weiterleiten) {
            aktionen.schreiben(ComposeKind.FORWARD, ziel)
        }
    }
}

/**
 * Symbol über Beschriftung, ein Drittel der Leiste: Drei Textknöpfe
 * nebeneinander sind breiter als 320 dp (#1935). Bei grosser Systemschrift
 * schrumpft die Beschriftung, statt mitten im Wort umzubrechen.
 */
@Composable
private fun RowScope.Antwortknopf(
    beschriftung: String,
    symbol: ImageVector,
    antippen: () -> Unit,
) {
    TextButton(antippen, Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 2.dp, vertical = 8.dp)) {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(symbol, contentDescription = null)
            val stil = MaterialTheme.typography.labelMedium
            Text(
                beschriftung,
                style = stil,
                maxLines = 1,
                autoSize = TextAutoSize.StepBased(minFontSize = KLEINSTE_SCHRIFT, maxFontSize = stil.fontSize),
            )
        }
    }
}

/** Klein in `sp`: Gebraucht wird sie nur bei grosser Systemschrift, und die vergrössert sie wieder. */
private val KLEINSTE_SCHRIFT = 5.sp

/**
 * Ein Link verlässt die App erst nach Rückfrage, mit dem Ziel vor Augen — und
 * nur zu Web und Mail. Alles andere (`intent:`, `file:` …) bleibt ohne
 * Rückfrage ungeöffnet, wie unter iOS.
 */
@Composable
internal fun LinkRueckfrage(
    ziel: String,
    schliessen: () -> Unit,
) {
    if (!Abschottung.oeffenbar(ziel)) {
        LaunchedEffect(ziel) { schliessen() }
        return
    }
    val oeffner = LocalUriHandler.current
    AlertDialog(
        onDismissRequest = schliessen,
        title = { Text(stringResource(R.string.link_open_question)) },
        text = { Text(ziel) },
        confirmButton = {
            TextButton(onClick = {
                schliessen()
                oeffner.openUri(ziel)
            }) { Text(stringResource(R.string.open)) }
        },
        dismissButton = { TextButton(onClick = schliessen) { Text(stringResource(R.string.cancel)) } },
    )
}
