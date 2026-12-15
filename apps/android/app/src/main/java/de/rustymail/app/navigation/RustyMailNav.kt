package de.rustymail.app.navigation

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.navigation3.rememberViewModelStoreNavEntryDecorator
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import de.rustymail.app.AppGraph
import de.rustymail.app.einrichten.EinrichtenAktionen
import de.rustymail.app.einrichten.EinrichtenScreen
import de.rustymail.app.einrichten.EinrichtenViewModel
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.lesen.GespraechAktionen
import de.rustymail.app.lesen.GespraechScreen
import de.rustymail.app.lesen.GespraechViewModel
import de.rustymail.app.postfach.PostfachAktionen
import de.rustymail.app.postfach.PostfachScreen
import de.rustymail.app.postfach.PostfachViewModel
import de.rustymail.app.schreiben.SchreibenAktionen
import de.rustymail.app.schreiben.SchreibenScreen
import de.rustymail.app.schreiben.SchreibenViewModel
import de.rustymail.app.suche.SucheAktionen
import de.rustymail.app.suche.SucheScreen
import de.rustymail.app.suche.SucheViewModel
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Suchtreffer
import de.rustymail.kern.ThreadZeile

/** Die Bildschirme der App, nach [AppViewModel.stapel]. */
@Composable
fun RustyMailNav(
    graph: AppGraph,
    navigation: AppViewModel,
) {
    NavDisplay(
        backStack = navigation.stapel,
        onBack = navigation::zurueck,
        // Ein ViewModel je Bildschirm, das mit ihm geht.
        entryDecorators =
            listOf(
                rememberSaveableStateHolderNavEntryDecorator(),
                rememberViewModelStoreNavEntryDecorator(),
            ),
        entryProvider =
            entryProvider {
                entry<Route.Start> { Start(navigation) }
                entry<Route.Einrichten> { route -> Einrichten(graph, navigation, route) }
                entry<Route.Postfach> { Postfach(graph, navigation) }
                entry<Route.Gespraech> { route -> Gespraech(graph, navigation, route) }
                entry<Route.Schreiben> { route -> Schreiben(graph, navigation, route) }
                entry<Route.Suche> { route -> Suche(graph, navigation, route) }
            },
    )
}

@Composable
private fun Start(navigation: AppViewModel) {
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.padding(32.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val fehler = navigation.startFehler
            if (fehler == null) {
                CircularProgressIndicator()
            } else {
                Text(fehler, style = MaterialTheme.typography.bodyLarge)
                Button(onClick = navigation::starten) { Text("Noch einmal") }
            }
        }
    }
}

@Composable
private fun Einrichten(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Einrichten,
) {
    val einrichten = viewModel { EinrichtenViewModel(graph.kern) }
    val zustand by einrichten.zustand.collectAsStateWithLifecycle()
    if (zustand.fertig) {
        LaunchedEffect(Unit) {
            graph.wache.kontenGeaendert()
            navigation.eingerichtet()
        }
    }
    val aktionen =
        remember(einrichten) {
            object : EinrichtenAktionen {
                override fun aendern(aenderung: (Kontoformular) -> Kontoformular) = einrichten.aendern(aenderung)

                override fun anlegen() = einrichten.anlegen()

                override val zurueck: (() -> Unit)? = if (route.erstes) null else navigation::zurueck
            }
        }
    EinrichtenScreen(zustand, aktionen)
}

@Composable
private fun Postfach(
    graph: AppGraph,
    navigation: AppViewModel,
) {
    val postfach = viewModel { PostfachViewModel(graph.kern, graph.ereignisse.alle, graph.wache::ordnerZeigen) }
    val zustand by postfach.zustand.collectAsStateWithLifecycle()
    // Wieder oben im Stapel: Gelesenes, Gesendetes, Gelöschtes nachziehen.
    val oben = navigation.stapel.lastOrNull() == Route.Postfach
    LaunchedEffect(oben, navigation.stapel.size) { if (oben) postfach.neuLesen() }
    val aktionen =
        remember(postfach) {
            object : PostfachAktionen {
                override fun kontoWaehlen(kontoId: String) = postfach.kontoWaehlen(kontoId)

                override fun ordnerWaehlen(ordnerId: String) = postfach.ordnerWaehlen(ordnerId)

                override fun aktualisieren() = postfach.aktualisieren()

                override fun mehr() = postfach.mehr()

                override fun oeffnen(zeile: ThreadZeile) {
                    val stand = postfach.zustand.value
                    val ordnerId = stand.ordnerId ?: return
                    navigation.oeffnen(
                        if (stand.istEntwuerfe) {
                            Route.Schreiben(Schreibauftrag.Entwurf(ordnerId, zeile.threadId))
                        } else {
                            Route.Gespraech(ordnerId, zeile.threadId, zeile.betreff, zeile.markiert)
                        },
                    )
                }

                override fun schreiben() {
                    val kontoId = postfach.zustand.value.kontoId ?: return
                    navigation.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage(kontoId, Schreibart.NEU)))
                }

                override fun suchen() {
                    val kontoId = postfach.zustand.value.kontoId ?: return
                    navigation.oeffnen(Route.Suche(kontoId))
                }

                override fun kontoHinzufuegen() = navigation.oeffnen(Route.Einrichten(erstes = false))

                override fun meldungGezeigt() = postfach.meldungGezeigt()
            }
        }
    PostfachScreen(zustand, aktionen)
}

@Composable
private fun Gespraech(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Gespraech,
) {
    val gespraech = viewModel { GespraechViewModel(graph.kern, route.ordnerId, route.threadId, route.markiert) }
    val zustand by gespraech.zustand.collectAsStateWithLifecycle()
    if (zustand.weg) LaunchedEffect(Unit) { navigation.zurueck() }
    val kontoId = route.ordnerId.substringBefore('/')
    val aktionen =
        remember(gespraech) {
            object : GespraechAktionen {
                override fun zurueck() = navigation.zurueck()

                override fun schreiben(
                    art: Schreibart,
                    nachricht: NachrichtAnsicht,
                ) = navigation.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage(kontoId, art, nachricht.id)))

                override fun markieren() = gespraech.markieren()

                override fun ungelesen() = gespraech.ungelesen()

                override fun archivieren() = gespraech.archivieren()

                override fun loeschen() = gespraech.loeschen()

                override fun meldungGezeigt() = gespraech.meldungGezeigt()
            }
        }
    GespraechScreen(route.betreff, zustand, aktionen)
}

@Composable
private fun Schreiben(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Schreiben,
) {
    val schreiben = viewModel { SchreibenViewModel(graph.kern, route.auftrag, graph.bereich) }
    val zustand by schreiben.zustand.collectAsStateWithLifecycle()
    if (zustand.fertig) LaunchedEffect(Unit) { navigation.zurueck() }
    val aktionen =
        remember(schreiben) {
            object : SchreibenAktionen {
                override fun aendern(aenderung: (Entwurfsinhalt) -> Entwurfsinhalt) = schreiben.aendern(aenderung)

                override fun senden() = schreiben.senden()

                override fun verwerfen() = schreiben.verwerfen()

                override fun schliessen() = navigation.zurueck()

                override fun versandKlaeren(gesendet: Boolean) = schreiben.versandKlaeren(gesendet)

                override fun meldungGezeigt() = schreiben.meldungGezeigt()
            }
        }
    SchreibenScreen(zustand, aktionen)
}

@Composable
private fun Suche(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Suche,
) {
    val suche = viewModel { SucheViewModel(graph.kern, route.kontoId) }
    val zustand by suche.zustand.collectAsStateWithLifecycle()
    val aktionen =
        remember(suche) {
            object : SucheAktionen {
                override fun eingeben(abfrage: String) = suche.eingeben(abfrage)

                override fun oeffnen(treffer: Suchtreffer) =
                    navigation.oeffnen(
                        with(treffer.zeile) { Route.Gespraech(treffer.ordnerId, threadId, betreff, markiert) },
                    )

                override fun zurueck() = navigation.zurueck()
            }
        }
    SucheScreen(zustand, aktionen)
}
