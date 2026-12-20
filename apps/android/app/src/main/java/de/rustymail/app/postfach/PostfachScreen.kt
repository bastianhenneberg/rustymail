package de.rustymail.app.postfach

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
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
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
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
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.Meldungsleiste
import de.rustymail.app.ui.melden
import de.rustymail.app.ui.zusatzfarben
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
    hinweis: @Composable () -> Unit = {},
) {
    val schublade = rememberDrawerState(DrawerValue.Closed)
    val bereich = rememberCoroutineScope()
    val leiste = remember { SnackbarHostState() }
    val liste = rememberLazyListState()
    Meldungen(zustand, aktionen, leiste)
    // Zurück schliesst erst die Schublade, dann die Auswahl — sonst schlösse es die App.
    BackHandler(enabled = schublade.isOpen) { bereich.launch { schublade.close() } }
    BackHandler(enabled = !schublade.isOpen && zustand.auswahl.isNotEmpty()) { aktionen.auswahlAufheben() }
    ModalNavigationDrawer(
        drawerState = schublade,
        // Zu öffnen über den Knopf; ein Wischen nach rechts gehört den Zeilen (Archivieren).
        gesturesEnabled = schublade.isOpen,
        drawerContent = {
            ModalDrawerSheet {
                Schublade(zustand, aktionen) { bereich.launch { schublade.close() } }
            }
        },
    ) {
        Scaffold(
            topBar = {
                if (zustand.auswahl.isEmpty()) {
                    Kopfleiste(zustand, aktionen) { bereich.launch { schublade.open() } }
                } else {
                    Auswahlleiste(zustand, aktionen)
                }
            },
            floatingActionButton = {
                if (zustand.kontoId != null && zustand.auswahl.isEmpty()) {
                    Schreibknopf(liste, aktionen::schreiben)
                }
            },
            snackbarHost = { Meldungsleiste(leiste) },
        ) { innen ->
            Column(Modifier.padding(innen)) {
                hinweis()
                Filterleiste(zustand, aktionen)
                PullToRefreshBox(
                    isRefreshing = zustand.gleichtAb,
                    onRefresh = aktionen::aktualisieren,
                    modifier = Modifier.fillMaxSize(),
                ) {
                    Liste(zustand, aktionen, liste)
                }
            }
        }
    }
}

/** Beim Herunterscrollen bleibt nur der Stift; oben und beim Hochscrollen steht das Wort dabei. */
@Composable
private fun Schreibknopf(
    liste: LazyListState,
    schreiben: () -> Unit,
) {
    val offen by remember(liste) { derivedStateOf { !liste.canScrollBackward || liste.lastScrolledBackward } }
    ExtendedFloatingActionButton(
        onClick = schreiben,
        expanded = offen,
        // Das Symbol trägt den Namen: Den Text nimmt Material der Vorlesehilfe immer weg.
        icon = { Icon(Icons.Filled.Edit, contentDescription = "Schreiben") },
        text = { Text("Schreiben") },
    )
}

/** Die Leiste unten: Meldungen, und Umzüge mit „Rückgängig". */
@Composable
private fun Meldungen(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    leiste: SnackbarHostState,
) {
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.melden(meldung)
            aktionen.meldungGezeigt()
        }
    }
    zustand.quittung?.let { quittung ->
        LaunchedEffect(quittung) {
            val aktion = if (quittung.verschiebung != null) "Rückgängig" else null
            when (leiste.melden(quittung.text, aktion)) {
                SnackbarResult.ActionPerformed -> aktionen.rueckgaengig(quittung)

                // Abgelaufen, X oder gewischt: Der Umzug ist längst geschehen, nur das Angebot geht.
                SnackbarResult.Dismissed -> aktionen.quittungGezeigt()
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
            Text(
                zustand.gewaehlterOrdner?.beschriftung ?: "RustyMail",
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        navigationIcon = {
            IconButton(onClick = schubladeOeffnen) { Icon(Icons.Filled.Menu, contentDescription = "Ordner") }
        },
        actions = {
            IconButton(onClick = aktionen::suchen, enabled = zustand.kontoId != null) {
                Icon(Icons.Filled.Search, contentDescription = "Suchen")
            }
            Listenmenue(zustand, aktionen)
        },
    )
}

/**
 * Neue Post kommt oben dazu. Eine Liste hält sonst ihre bisherige erste
 * Zeile fest, und die neue läge unsichtbar darüber (so auf dem Emulator
 * gefunden). Wer weiter unten liest, wird nicht verschoben. Nach einem
 * anderen Filter oder einer anderen Sortierung beginnt die Liste oben.
 *
 * Als SideEffect: Er läuft nach der Komposition, aber vor dem Messen, das die
 * Position sonst schon an die alte Zeile gebunden hätte.
 */
@Composable
private fun ObenBleiben(
    liste: LazyListState,
    zustand: PostfachZustand,
) {
    val gesehen = remember { Gesehen(zustand.zeilen, zustand.listenstand) }
    SideEffect {
        if (gesehen.zeilen !== zustand.zeilen) {
            val andereListe = gesehen.listenstand != zustand.listenstand
            gesehen.zeilen = zustand.zeilen
            gesehen.listenstand = zustand.listenstand
            if (andereListe || (liste.firstVisibleItemIndex == 0 && liste.firstVisibleItemScrollOffset == 0)) {
                liste.requestScrollToItem(0)
            }
        }
    }
}

/** Welche Zeilen schon gezeigt wurden; kein Zustand, der neu zeichnen soll. */
private class Gesehen(
    var zeilen: List<ThreadZeile>,
    var listenstand: Int,
)

/**
 * Ruft [mehr], sobald [amEnde] gilt, und nach jeder Änderung der Liste wieder.
 *
 * `LaunchedEffect(amEnde, …) { if (amEnde) … }` genügt nicht: Beim schnellen
 * Wischen war [amEnde] im Augenblick des Effekts falsch und vor der nächsten
 * Komposition wieder wahr. Kein Schlüssel änderte sich, und die Ladezeile
 * drehte sich, ohne dass jemand holte (so auf dem Emulator gefunden).
 */
@Composable
internal fun AmEndeWeiter(
    amEnde: () -> Boolean,
    zustand: PostfachZustand,
    mehr: () -> Unit,
) {
    LaunchedEffect(zustand.zeilen.size, zustand.weitereMarke, zustand.nachschub, zustand.laedt) {
        snapshotFlow(amEnde).collect { if (it) mehr() }
    }
}

@Composable
private fun Liste(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    liste: LazyListState,
) {
    val amEnde by remember {
        derivedStateOf {
            val letzte =
                liste.layoutInfo.visibleItemsInfo
                    .lastOrNull()
                    ?.index ?: 0
            letzte >= liste.layoutInfo.totalItemsCount - NACHLADEN_AB
        }
    }
    AmEndeWeiter({ amEnde }, zustand, aktionen::mehr)
    ObenBleiben(liste, zustand)
    when {
        zustand.laedt && zustand.zeilen.isEmpty() -> {
            LinearProgressIndicator(Modifier.fillMaxWidth())
        }

        zustand.zeilen.isEmpty() && zustand.listenende == null -> {
            Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), contentAlignment = Alignment.Center) {
                Text(
                    leerHinweis(zustand),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(32.dp),
                )
            }
        }

        else -> {
            val auswaehlen = zustand.auswahl.isNotEmpty()
            LazyColumn(
                state = liste,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = PLATZ_FUER_DEN_KNOPF),
            ) {
                items(zustand.zeilen, key = { it.threadId }) { zeile ->
                    val tippen = {
                        if (auswaehlen) aktionen.auswahlWechseln(zeile.threadId) else aktionen.oeffnen(zeile)
                    }
                    val zeichnen = @Composable {
                        Zeile(
                            zeile,
                            entwurf = zustand.istEntwuerfe,
                            gewaehlt = zeile.threadId in zustand.auswahl,
                            oeffnen = tippen,
                            lang = { aktionen.auswahlWechseln(zeile.threadId) },
                        )
                    }
                    // Wischen nur ausserhalb einer Auswahl und nicht bei Entwürfen:
                    // Ein Entwurf hat kein Archiv, und Verwerfen fragt erst.
                    if (auswaehlen || zustand.istEntwuerfe) {
                        zeichnen()
                    } else {
                        Wischbar(zeile.threadId, aktionen) { zeichnen() }
                    }
                    HorizontalDivider()
                }
                zustand.listenende?.let { ende ->
                    item(key = "ende") { Endzeile(ende, zustand.nachschub, aktionen::aeltereHolen) }
                }
            }
        }
    }
}

@Composable
private fun Schublade(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    schliessen: () -> Unit,
) {
    // Nur Konten und Ordner rollen: „Einstellungen“ bleibt auch mit vielen Ordnern in Sicht (#11623).
    Column(Modifier.fillMaxHeight()) {
        KontenUndOrdner(zustand, aktionen, schliessen, Modifier.weight(1f))
        HorizontalDivider()
        Schubladenfuss(aktionen, schliessen)
    }
}

@Composable
private fun KontenUndOrdner(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
    schliessen: () -> Unit,
    modifier: Modifier,
) {
    Column(modifier.verticalScroll(rememberScrollState()).padding(vertical = 12.dp)) {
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
    }
}

@Composable
private fun Schubladenfuss(
    aktionen: PostfachAktionen,
    schliessen: () -> Unit,
) {
    Column(Modifier.padding(vertical = 8.dp)) {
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
        NavigationDrawerItem(
            label = { Text("Einstellungen") },
            icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
            selected = false,
            onClick = {
                schliessen()
                aktionen.einstellungen()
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
    if (ordner.ungelesen == 0u) return
    Badge(containerColor = zusatzfarben.zaehler, contentColor = zusatzfarben.aufZaehler) {
        Text(ordner.ungelesen.toString())
    }
}

private const val NACHLADEN_AB = 5

/** Der Knopf (56) und 16 darunter und darüber; die Systemleiste zieht der Scaffold schon ab. */
private val PLATZ_FUER_DEN_KNOPF = 88.dp
