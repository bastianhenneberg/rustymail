package de.rustymail.app.postfach

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Badge
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.kurzeZeit
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.ThreadZeile
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PostfachScreen(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
) {
    val schublade = rememberDrawerState(DrawerValue.Closed)
    val bereich = rememberCoroutineScope()
    val leiste = remember { SnackbarHostState() }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.showSnackbar(meldung)
            aktionen.meldungGezeigt()
        }
    }
    // Zurück schliesst erst die Schublade — sonst schlösse es die App.
    BackHandler(enabled = schublade.isOpen) { bereich.launch { schublade.close() } }
    ModalNavigationDrawer(
        drawerState = schublade,
        drawerContent = {
            ModalDrawerSheet {
                Schublade(zustand, aktionen) { bereich.launch { schublade.close() } }
            }
        },
    ) {
        Scaffold(
            topBar = { Kopfleiste(zustand, aktionen) { bereich.launch { schublade.open() } } },
            floatingActionButton = {
                if (zustand.kontoId != null) {
                    ExtendedFloatingActionButton(
                        onClick = aktionen::schreiben,
                        icon = { Icon(Icons.Filled.Edit, contentDescription = null) },
                        text = { Text("Schreiben") },
                    )
                }
            },
            snackbarHost = { SnackbarHost(leiste) },
        ) { innen ->
            PullToRefreshBox(
                isRefreshing = zustand.gleichtAb,
                onRefresh = aktionen::aktualisieren,
                modifier = Modifier.padding(innen).fillMaxSize(),
            ) {
                Liste(zustand, aktionen)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Kopfleiste(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    schubladeOeffnen: () -> Unit,
) {
    TopAppBar(
        title = {
            Text(zustand.gewaehlterOrdner?.beschriftung ?: "RustyMail", maxLines = 1, overflow = TextOverflow.Ellipsis)
        },
        navigationIcon = {
            IconButton(onClick = schubladeOeffnen) { Icon(Icons.Filled.Menu, contentDescription = "Ordner") }
        },
        actions = {
            IconButton(onClick = aktionen::suchen, enabled = zustand.kontoId != null) {
                Icon(Icons.Filled.Search, contentDescription = "Suchen")
            }
        },
    )
}

/**
 * Neue Post kommt oben dazu. Eine Liste hält sonst ihre bisherige erste
 * Zeile fest, und die neue läge unsichtbar darüber (so auf dem Emulator
 * gefunden). Wer weiter unten liest, wird nicht verschoben.
 *
 * Als SideEffect: Er läuft nach der Komposition, aber vor dem Messen, das die
 * Position sonst schon an die alte Zeile gebunden hätte.
 */
@Composable
private fun ObenBleiben(
    liste: LazyListState,
    zeilen: List<ThreadZeile>,
) {
    val gesehen = remember { Gesehen(zeilen) }
    SideEffect {
        if (gesehen.zeilen !== zeilen) {
            gesehen.zeilen = zeilen
            if (liste.firstVisibleItemIndex == 0 && liste.firstVisibleItemScrollOffset == 0) {
                liste.requestScrollToItem(0)
            }
        }
    }
}

/** Welche Zeilen schon gezeigt wurden; kein Zustand, der neu zeichnen soll. */
private class Gesehen(
    var zeilen: List<ThreadZeile>,
)

@Composable
private fun Liste(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
) {
    val liste = rememberLazyListState()
    val amEnde by remember {
        derivedStateOf {
            val letzte =
                liste.layoutInfo.visibleItemsInfo
                    .lastOrNull()
                    ?.index ?: 0
            letzte >= liste.layoutInfo.totalItemsCount - NACHLADEN_AB
        }
    }
    LaunchedEffect(amEnde, zustand.weitereMarke) { if (amEnde) aktionen.mehr() }
    ObenBleiben(liste, zustand.zeilen)
    when {
        zustand.laedt && zustand.zeilen.isEmpty() -> {
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }

        zustand.zeilen.isEmpty() -> {
            Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), contentAlignment = Alignment.Center) {
                Text(
                    if (zustand.istEntwuerfe) "Keine Entwürfe." else "Keine Nachrichten in diesem Ordner.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(32.dp),
                )
            }
        }

        else -> {
            LazyColumn(state = liste, modifier = Modifier.fillMaxSize()) {
                items(zustand.zeilen, key = { it.threadId }) { zeile ->
                    Zeile(zeile, entwurf = zustand.istEntwuerfe) { aktionen.oeffnen(zeile) }
                    HorizontalDivider()
                }
            }
        }
    }
}

/** Eine Gesprächszeile. Ungelesenes fett und mit Punkt. */
@Composable
internal fun Zeile(
    zeile: ThreadZeile,
    entwurf: Boolean,
    oeffnen: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = oeffnen)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Box(Modifier.padding(top = 6.dp).size(8.dp)) {
            if (zeile.ungelesen) {
                Box(Modifier.size(8.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
            }
        }
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Kopf(zeile, entwurf)
            Betreff(zeile)
            if (zeile.vorschau.isNotBlank()) {
                Text(
                    zeile.vorschau,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Wer, wie viele Nachrichten, wann. */
@Composable
private fun Kopf(
    zeile: ThreadZeile,
    entwurf: Boolean,
) {
    val gewicht = if (zeile.ungelesen) FontWeight.Bold else FontWeight.Normal
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text = beteiligte(zeile, entwurf),
            fontWeight = gewicht,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.anzahl > 1u) {
            Text(
                " ${zeile.anzahl}",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.width(8.dp))
        Text(
            kurzeZeit(zeile.letzteNachrichtAm),
            style = MaterialTheme.typography.labelMedium,
            fontWeight = gewicht,
            color = with(MaterialTheme.colorScheme) { if (zeile.ungelesen) primary else onSurfaceVariant },
        )
    }
}

/** Betreff, Anhang, Stern. */
@Composable
private fun Betreff(zeile: ThreadZeile) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            zeile.betreff,
            fontWeight = if (zeile.ungelesen) FontWeight.Bold else FontWeight.Normal,
            style = MaterialTheme.typography.bodyMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.hatAnhang) Text("📎", style = MaterialTheme.typography.bodySmall)
        if (zeile.markiert) {
            Icon(
                Icons.Filled.Star,
                contentDescription = "Markiert",
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(16.dp),
            )
        }
    }
}

private fun beteiligte(
    zeile: ThreadZeile,
    entwurf: Boolean,
): String {
    val namen = zeile.beteiligte.joinToString(", ")
    return when {
        entwurf -> if (namen.isEmpty()) "Entwurf" else "An $namen"
        namen.isEmpty() -> "(unbekannt)"
        else -> namen
    }
}

@Composable
private fun Schublade(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    schliessen: () -> Unit,
) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 12.dp)) {
        zustand.konten.forEach { konto ->
            NavigationDrawerItem(
                label = { Kontozeile(konto) },
                selected = konto.id == zustand.kontoId,
                onClick = {
                    if (konto.id != zustand.kontoId) aktionen.kontoWaehlen(konto.id)
                    schliessen()
                },
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        zustand.ordner.forEach { ordner ->
            NavigationDrawerItem(
                label = { Text(ordner.beschriftung, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                badge = { Zaehler(ordner) },
                selected = ordner.id == zustand.ordnerId,
                onClick = {
                    aktionen.ordnerWaehlen(ordner.id)
                    schliessen()
                },
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        NavigationDrawerItem(
            label = { Text("Konto hinzufügen") },
            icon = { Icon(Icons.Filled.Add, contentDescription = null) },
            selected = false,
            onClick = {
                schliessen()
                aktionen.kontoHinzufuegen()
            },
            modifier = Modifier.padding(horizontal = 12.dp),
        )
    }
}

@Composable
private fun Kontozeile(konto: KontoAnsicht) {
    Column {
        Text(konto.beschriftung, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        val zustand =
            when (val gesundheit = konto.gesundheit) {
                is Gesundheit.Kaputt -> gesundheit.grund
                is Gesundheit.AnmeldungNoetig -> "Neu anmelden: ${gesundheit.grund}"
                is Gesundheit.Wacklig -> gesundheit.grund
                else -> null
            }
        zustand?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error, maxLines = 2)
        }
    }
}

@Composable
private fun Zaehler(ordner: OrdnerAnsicht) {
    if (ordner.ungelesen > 0u) Badge { Text(ordner.ungelesen.toString()) }
}

private const val NACHLADEN_AB = 5
