package de.rustymail.app.navigation

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.navigation3.rememberViewModelStoreNavEntryDecorator
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import de.rustymail.app.AppGraph
import de.rustymail.app.R
import de.rustymail.app.aktualisierung.Aktualisierungshinweis
import de.rustymail.app.einrichten.EinrichtenAktionen
import de.rustymail.app.einrichten.EinrichtenScreen
import de.rustymail.app.einrichten.EinrichtenViewModel
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.einstellungen.Aussehen
import de.rustymail.app.einstellungen.EinstellungenAktionen
import de.rustymail.app.einstellungen.EinstellungenScreen
import de.rustymail.app.einstellungen.EinstellungenViewModel
import de.rustymail.app.einstellungen.Fertig
import de.rustymail.app.einstellungen.KontoAktionen
import de.rustymail.app.einstellungen.KontoScreen
import de.rustymail.app.einstellungen.KontoViewModel
import de.rustymail.app.einstellungen.Meldestand
import de.rustymail.app.einstellungen.PushActions
import de.rustymail.app.einstellungen.ReadingActions
import de.rustymail.app.kern.AreaFilter
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.MailFont
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.ReadingOrder
import de.rustymail.app.kern.Ziel
import de.rustymail.app.lesen.ConversationSuggestions
import de.rustymail.app.lesen.GespraechAktionen
import de.rustymail.app.lesen.GespraechScreen
import de.rustymail.app.lesen.GespraechViewModel
import de.rustymail.app.lesen.Gespraechsort
import de.rustymail.app.lesen.ReadingLook
import de.rustymail.app.lesen.Stapel
import de.rustymail.app.lesen.Suggestion
import de.rustymail.app.lesen.SummaryViewModel
import de.rustymail.app.lesen.antwortziel
import de.rustymail.app.postfach.PostfachAktionen
import de.rustymail.app.postfach.PostfachScreen
import de.rustymail.app.postfach.PostfachViewModel
import de.rustymail.app.postfach.eingangZeigen
import de.rustymail.app.schreiben.SchreibenAktionen
import de.rustymail.app.schreiben.SchreibenScreen
import de.rustymail.app.schreiben.SchreibenViewModel
import de.rustymail.app.suche.SucheAktionen
import de.rustymail.app.suche.SucheScreen
import de.rustymail.app.suche.SucheViewModel
import de.rustymail.app.ui.Hauptknopf
import de.rustymail.app.ui.LocalMailFont
import de.rustymail.core.AccountArea
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.ComposeKind
import de.rustymail.core.DraftContent
import de.rustymail.core.DraftFile
import de.rustymail.core.ListFilter
import de.rustymail.core.MessageInfo
import de.rustymail.core.Provider
import de.rustymail.core.RefusedMoves
import de.rustymail.core.SearchHit
import de.rustymail.core.SignatureKind
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadSummary
import de.rustymail.core.Tone
import de.rustymail.core.folderForRole
import de.rustymail.core.senderAvatar
import kotlinx.coroutines.launch

/** Die Bildschirme der App, nach [AppViewModel.stapel]. */
@Composable
fun RustyMailNav(
    graph: AppGraph,
    navigation: AppViewModel,
) {
    val mailFont by graph.mailFont.font.collectAsStateWithLifecycle()
    CompositionLocalProvider(LocalMailFont provides mailFont) { Seiten(graph, navigation) }
}

@Composable
private fun Seiten(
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
                entry<Route.Einstellungen> { Einstellungen(graph, navigation) }
                entry<Route.Konto> { route -> Konto(graph, navigation, route) }
                entry<Route.Assistant> { Assistant(graph, navigation) }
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
                Hauptknopf(onClick = navigation::starten) { Text(stringResource(R.string.once_more)) }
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
    val einrichten = viewModel { EinrichtenViewModel(graph.kern, graph.browserlauf, texts = graph.texts) }
    val zustand by einrichten.zustand.collectAsStateWithLifecycle()
    if (zustand.fertig) {
        LaunchedEffect(Unit) {
            graph.wache.kontenGeaendert()
            graph.refreshPushes()
            navigation.eingerichtet()
        }
    }
    val keinBrowser = stringResource(R.string.no_browser_for_login)
    val aktionen =
        remember(einrichten, keinBrowser) {
            object : EinrichtenAktionen {
                override fun aendern(aenderung: (Kontoformular) -> Kontoformular) = einrichten.aendern(aenderung)

                override fun chooseArea(area: AccountArea) = einrichten.chooseArea(area)

                override fun anlegen() = einrichten.anlegen()

                override fun mitAnbieter(anbieter: Provider) = einrichten.mitAnbieter(anbieter)

                override fun browserGeoeffnet(fehlt: Boolean) =
                    if (fehlt) {
                        einrichten.browserAbbrechen(keinBrowser)
                    } else {
                        einrichten.browserGeoeffnet()
                    }

                override fun browserNochEinmal() = einrichten.browserNochEinmal()

                override fun browserAbbrechen() = einrichten.browserAbbrechen()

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
    val postfach =
        viewModel {
            PostfachViewModel(
                graph.kern,
                graph.ereignisse.forMailbox,
                graph.wache::ordnerZeigen,
                graph.quittungen.alle,
                folderForRole = ::folderForRole,
                texts = graph.texts,
                areaAtStart = graph.areaFilter.filter,
                rememberArea = graph.areaFilter::set,
            )
        }
    val zustand by postfach.zustand.collectAsStateWithLifecycle()
    navigation.eingangWunsch?.let { ziel ->
        LaunchedEffect(ziel) {
            postfach.eingangZeigen(ziel.kontoId, ziel.ordnerId)
            navigation.eingangGezeigt()
        }
    }
    // Wieder oben im Stapel: Gelesenes, Gesendetes, Gelöschtes nachziehen.
    val oben = navigation.stapel.lastOrNull() == Route.Postfach
    LaunchedEffect(oben, navigation.stapel.size) { if (oben) postfach.neuLesen() }
    val aktionen =
        remember(postfach) {
            object : PostfachAktionen {
                override fun chooseArea(filter: AreaFilter) = postfach.area.choose(filter)

                override fun kontoWaehlen(kontoId: String) = postfach.kontoWaehlen(kontoId)

                override fun ordnerWaehlen(ordnerId: String) = postfach.ordnerWaehlen(ordnerId)

                override fun filtern(filter: ListFilter) = postfach.liste.filtern(filter)

                override fun sortieren(sortierung: SortOrder) = postfach.liste.sortieren(sortierung)

                override fun aeltereHolen() = postfach.blaettern.aeltereHolen()

                override fun aktualisieren() = postfach.aktualisieren()

                override fun syncAccount(accountId: String) = postfach.accountSync.press(accountId)

                override fun mehr() = postfach.mehr()

                override fun oeffnen(zeile: ThreadSummary) {
                    val stand = postfach.zustand.value
                    val ordnerId = stand.ordnerId ?: return
                    navigation.oeffnen(
                        if (stand.istEntwuerfe) {
                            Route.Schreiben(Schreibauftrag.Entwurf(ordnerId, zeile.threadId))
                        } else {
                            Route.Gespraech(ordnerId, zeile.threadId, zeile.subject, zeile.flagged)
                        },
                    )
                }

                override fun schreiben() {
                    val kontoId = postfach.zustand.value.kontoId ?: return
                    navigation.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage(kontoId, ComposeKind.NEW)))
                }

                override fun suchen() {
                    val kontoId = postfach.zustand.value.kontoId ?: return
                    navigation.oeffnen(Route.Suche(kontoId))
                }

                override fun kontoHinzufuegen() = navigation.oeffnen(Route.Einrichten(erstes = false))

                override fun einstellungen() = navigation.oeffnen(Route.Einstellungen)

                override fun meldungGezeigt() = postfach.meldungGezeigt()

                override fun auswahlWechseln(threadId: String) = postfach.umzug.auswahlWechseln(threadId)

                override fun auswahlAufheben() = postfach.umzug.auswahlAufheben()

                override fun wegraeumen(
                    threadIds: List<String>,
                    ziel: Ziel,
                ) = postfach.umzug.wegraeumen(threadIds, ziel)

                override fun verschieben(
                    threadIds: List<String>,
                    nachOrdnerId: String,
                ) = postfach.umzug.verschieben(threadIds, nachOrdnerId)

                override fun schlummern(
                    threadIds: List<String>,
                    bis: Long,
                ) = postfach.umzug.schlummern(threadIds, bis)

                override fun entwuerfeVerwerfen(schluessel: List<String>) =
                    postfach.umzug.entwuerfeVerwerfen(schluessel)

                override fun rueckgaengig(quittung: Quittung) = postfach.umzug.rueckgaengig(quittung)

                override fun quittungGezeigt() = postfach.umzug.quittungGezeigt()

                override fun retryMove(refused: RefusedMoves) = postfach.refusals.retry(refused)

                override fun refusedShown() = postfach.refusals.shown()

                override fun askEmptyTrash() = postfach.emptyTrash.ask()

                override fun confirmEmptyTrash() = postfach.emptyTrash.confirm()

                override fun cancelEmptyTrash() = postfach.emptyTrash.cancel()

                override fun setSeen(
                    threadIds: List<String>,
                    seen: Boolean,
                ) = postfach.flags.setSeen(threadIds, seen)

                override fun answer(
                    threadId: String,
                    kind: ComposeKind,
                ) = postfach.reply.target(threadId) { kontoId, messageId ->
                    navigation.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage(kontoId, kind, messageId)))
                }

                override fun setFlagged(
                    threadIds: List<String>,
                    flagged: Boolean,
                ) = postfach.flags.setFlagged(threadIds, flagged)
            }
        }
    PostfachScreen(zustand, aktionen) { NeuereFassung(graph) }
}

@Composable
private fun NeuereFassung(graph: AppGraph) {
    val fassung by graph.aktualisierung.neuere.collectAsStateWithLifecycle()
    val stand by graph.installation.stand.collectAsStateWithLifecycle()
    fassung?.let {
        Aktualisierungshinweis(
            fassung = it,
            stand = stand,
            darf = graph.uebergabe::erlaubt,
            starten = { graph.installation.starten(it) },
            abbrechen = graph.installation::abbrechen,
        )
    }
}

@Composable
private fun Gespraech(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Gespraech,
) {
    val gespraech =
        viewModel {
            GespraechViewModel(
                graph.kern,
                Gespraechsort(route.ordnerId, route.threadId, route.markiert),
                graph.ereignisse.alle,
                graph.quittungen::melden,
                texts = graph.texts,
                folderForRole = ::folderForRole,
            )
        }
    val summary =
        viewModel { SummaryViewModel(graph.kern, Gespraechsort(route.ordnerId, route.threadId), texts = graph.texts) }
    val attachments = attachments(graph)
    val ort = Gespraechsort(route.ordnerId, route.threadId)
    // Wieder oben im Stapel, also zurück aus der Schreibmaske — oder aus den Einstellungen des Assistenten.
    val oben = navigation.stapel.lastOrNull() == route
    var verdeckt by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(oben) {
        if (oben && verdeckt) {
            gespraech.lesestand.eigeneHolen()
            summary.refresh()
        }
        verdeckt = !oben
    }
    val zustand by gespraech.zustand.collectAsStateWithLifecycle()
    if (zustand.weg) LaunchedEffect(Unit) { navigation.zurueck() }
    val kontoId = route.ordnerId.substringBefore('/')
    val aktionen =
        remember(gespraech) {
            object : GespraechAktionen {
                override fun zurueck() = navigation.zurueck()

                override fun schreiben(
                    art: ComposeKind,
                    nachricht: MessageInfo,
                ) = navigation.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage(kontoId, art, nachricht.id)))

                override fun umklappen(schritt: (Stapel) -> Stapel) = gespraech.lesestand.umklappen(schritt)

                override fun markieren() = gespraech.markieren()

                override fun ungelesen() = gespraech.ungelesen()

                override fun archivieren() = gespraech.archivieren()

                override fun loeschen() = gespraech.loeschen()

                override fun schlummern(bis: Long) = gespraech.schlummern(bis)

                override fun ordnerHolen() = gespraech.ordnerHolen()

                override fun verschieben(nachOrdnerId: String) = gespraech.verschieben(nachOrdnerId)

                override fun meldungGezeigt() {
                    if (gespraech.zustand.value.meldung !=
                        null
                    ) {
                        gespraech.meldungGezeigt()
                    } else {
                        attachments.messageShown()
                    }
                }

                override fun summarize() = summary.summarize()

                override fun closeSummary() = summary.close()

                override fun assistantSettings() = navigation.oeffnen(Route.Assistant)

                /** Into the compose form; from there on it is a draft like any other. */
                private fun open(reply: Suggestion.Reply) {
                    graph.replyHandover.put(reply)
                    graph.suggestions.closeReply(ort)
                    navigation.oeffnen(
                        Route.Schreiben(Schreibauftrag.Vorlage(kontoId, ComposeKind.REPLY, reply.answered)),
                    )
                }

                override fun suggestReply() {
                    val now = gespraech.zustand.value
                    antwortziel(now.nachrichten, now.stapel)?.let {
                        graph.suggestions.suggestReply(ort, it.id)
                    }
                }

                override fun reviseReply(instruction: String) = graph.suggestions.reviseReply(ort, instruction)

                override fun openReply() = graph.suggestions.openReply(ort, ::open)

                override fun closeReply() = graph.suggestions.closeReply(ort)

                override fun suggestFolder() = graph.suggestions.suggestFolder(ort)

                override fun moveToSuggested(folder: Suggestion.Folder) {
                    graph.suggestions.closeFolder(ort)
                    gespraech.verschieben(folder.folderId, folder.name)
                }

                override fun closeFolder() = graph.suggestions.closeFolder(ort)

                override fun openAttachment(anhang: AttachmentInfo) = attachments.open(anhang)

                override fun shareAttachment(anhang: AttachmentInfo) = attachments.share(anhang)
            }
        }
    val order by graph.readingOrder.order.collectAsStateWithLifecycle()
    val attachmentPlace by graph.attachmentPlace.place.collectAsStateWithLifecycle()
    val summaryState by summary.state.collectAsStateWithLifecycle()
    val suggestions by graph.suggestions.state.collectAsStateWithLifecycle()
    val attachmentBusy by attachments.busy.collectAsStateWithLifecycle()
    val attachmentMessage by attachments.message.collectAsStateWithLifecycle()
    GespraechScreen(
        route.betreff,
        // One bar for both: the conversation's message first.
        zustand.copy(meldung = zustand.meldung ?: attachmentMessage),
        aktionen,
        gespraech.bilder,
        ReadingLook(
            newestFirst = order == ReadingOrder.NEWEST_FIRST,
            avatar = ::senderAvatar,
            summary = summaryState,
            suggestions = suggestions[ort] ?: ConversationSuggestions(),
            attachmentBusy = attachmentBusy,
            attachmentPlace = attachmentPlace,
        ),
    )
}

@Composable
private fun Schreiben(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Schreiben,
) {
    val schreiben =
        viewModel {
            val answered = (route.auftrag as? Schreibauftrag.Vorlage)?.bezugNachrichtId
            SchreibenViewModel(
                graph.kern,
                route.auftrag,
                graph.bereich,
                texts = graph.texts,
                suggested = graph.replyHandover.take(answered),
            )
        }
    val writing by schreiben.writing.state.collectAsStateWithLifecycle()
    // Also on coming back from the assistant's settings.
    LaunchedEffect(schreiben) { schreiben.writing.refresh() }
    val zustand by schreiben.zustand.collectAsStateWithLifecycle()
    if (zustand.fertig) LaunchedEffect(Unit) { navigation.zurueck() }
    val aktionen =
        remember(schreiben) {
            object : SchreibenAktionen {
                override fun aendern(aenderung: (DraftContent) -> DraftContent) = schreiben.aendern(aenderung)

                override fun senden() = schreiben.senden()

                override fun verwerfen() = schreiben.verwerfen()

                override fun schliessen() = navigation.zurueck()

                override fun versandKlaeren(gesendet: Boolean) = schreiben.versandKlaeren(gesendet)

                override fun meldungGezeigt() = schreiben.meldungGezeigt()

                override fun schreibweiseWaehlen(formatiert: Boolean) = schreiben.schreibweiseWaehlen(formatiert)

                override fun nurTextAntworten(bestaetigt: Boolean) = schreiben.nurTextAntworten(bestaetigt)

                override fun htmlEinfuegen(html: String) = schreiben.htmlEinfuegen(html)

                override fun bildEinfuegen(datei: DraftFile) = schreiben.bildEinfuegen(datei)

                override fun attach(dateien: List<DraftFile>) = schreiben.attach(dateien)

                override fun removeAttachment(anhangId: String) = schreiben.removeAttachment(anhangId)

                override fun proofread() = schreiben.writing.proofread()

                override fun rephrase(tone: Tone) = schreiben.writing.rephrase(tone)

                override fun adoptRevision() = schreiben.writing.adopt()

                override fun closeWriting() = schreiben.writing.close()

                override fun undoRevision() = schreiben.undoRevision()

                override fun revisionShown() = schreiben.revisionShown()

                override fun closeSuggestionLabel() = schreiben.closeSuggestionLabel()

                override fun assistantSettings() {
                    schreiben.writing.close()
                    navigation.oeffnen(Route.Assistant)
                }
            }
        }
    SchreibenScreen(zustand, aktionen, writing)
}

@Composable
private fun Suche(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Suche,
) {
    val suche = viewModel { SucheViewModel(graph.kern, route.kontoId, graph.texts) }
    val zustand by suche.zustand.collectAsStateWithLifecycle()
    val aktionen =
        remember(suche) {
            object : SucheAktionen {
                override fun eingeben(abfrage: String) = suche.eingeben(abfrage)

                override fun aufDemServerSuchen() = suche.aufDemServerSuchen()

                override fun oeffnen(treffer: SearchHit) =
                    navigation.oeffnen(
                        with(treffer.row) { Route.Gespraech(treffer.folderId, threadId, subject, flagged) },
                    )

                override fun zurueck() = navigation.zurueck()
            }
        }
    SucheScreen(zustand, aktionen)
}

@Composable
private fun Einstellungen(
    graph: AppGraph,
    navigation: AppViewModel,
) {
    val einstellungen = viewModel { EinstellungenViewModel(graph.kern) }
    val stand by einstellungen.stand.collectAsStateWithLifecycle()
    val modus by graph.darstellung.modus.collectAsStateWithLifecycle()
    val farbschema by graph.farbwahl.schema.collectAsStateWithLifecycle()
    val readingOrder by graph.readingOrder.order.collectAsStateWithLifecycle()
    val mailFont by graph.mailFont.font.collectAsStateWithLifecycle()
    val attachmentPlace by graph.attachmentPlace.place.collectAsStateWithLifecycle()
    val benachrichtigungen by graph.benachrichtigungen.an.collectAsStateWithLifecycle()
    val push by graph.pushes.state.collectAsStateWithLifecycle()
    val erlaubnis = rememberErlaubnis(graph)
    val oben = navigation.stapel.lastOrNull() == Route.Einstellungen
    LaunchedEffect(erlaubnis.erteilt, benachrichtigungen) { graph.refreshPushes() }
    LaunchedEffect(oben) { if (oben) einstellungen.neuLesen() }
    val aktionen =
        remember(einstellungen) {
            object : EinstellungenAktionen {
                override fun konto(kontoId: String) = navigation.oeffnen(Route.Konto(kontoId))

                override fun kontoHinzufuegen() = navigation.oeffnen(Route.Einrichten(erstes = false))

                override fun assistant() = navigation.oeffnen(Route.Assistant)

                override fun darstellung(modus: Modus) = graph.darstellung.setzen(modus)

                override fun farbschema(schema: Farbschema) = graph.farbwahl.setzen(schema)

                override val reading =
                    object : ReadingActions {
                        override fun order(order: ReadingOrder) = graph.readingOrder.set(order)

                        override fun attachments(place: AttachmentPlace) = graph.attachmentPlace.set(place)

                        override fun font(font: MailFont) = graph.mailFont.set(font)
                    }

                override fun benachrichtigungen(an: Boolean) {
                    graph.benachrichtigungen.setzen(an)
                    if (an) erlaubnis.fragen()
                }

                override val push =
                    object : PushActions {
                        override fun switch(on: Boolean) {
                            graph.bereich.launch { graph.pushes.switch(on) }
                        }

                        override fun choose(packageName: String) {
                            graph.bereich.launch { graph.pushes.choose(packageName) }
                        }
                    }

                override fun erlauben() = erlaubnis.systemEinstellungen()

                override fun bilderfreigabeEntfernen(absender: String) = einstellungen.bilderfreigabeEntfernen(absender)

                override fun zurueck() = navigation.zurueck()
            }
        }
    EinstellungenScreen(
        stand,
        Aussehen(modus, farbschema, readingOrder, mailFont, attachmentPlace),
        Meldestand(benachrichtigungen, erlaubnis.erteilt, push),
        graph.version,
        aktionen,
    )
}

@Composable
private fun Konto(
    graph: AppGraph,
    navigation: AppViewModel,
    route: Route.Konto,
) {
    val konto =
        viewModel {
            KontoViewModel(graph.kern, route.kontoId, texts = graph.texts, beforeRemoval = graph.pushes::beforeRemoval)
        }
    val zustand by konto.zustand.collectAsStateWithLifecycle()
    zustand.fertig?.let { fertig ->
        LaunchedEffect(fertig) {
            // Eine geänderte Verbindung braucht eine neue Beobachtung, ein entferntes Konto keine mehr.
            graph.wache.kontenGeaendert(neuStarten = route.kontoId)
            if (fertig == Fertig.GESPEICHERT) graph.bereich.launch { graph.pushes.edited(route.kontoId) }
            if (fertig == Fertig.ENTFERNT) navigation.kontoEntfernt() else navigation.zurueck()
        }
    }
    val aktionen =
        remember(konto) {
            object : KontoAktionen {
                override fun aendern(aenderung: (Kontoformular) -> Kontoformular) = konto.aendern(aenderung)

                override fun beschriftungAendern(text: String) = konto.beschriftungAendern(text)

                override fun chooseArea(area: AccountArea) = konto.chooseArea(area)

                override fun signaturAendern(text: String) = konto.signaturAendern(text)

                override fun signaturartWaehlen(art: SignatureKind) = konto.signaturartWaehlen(art)

                override fun htmlImportieren(html: String) = konto.htmlImportieren(html)

                override fun bildEinfuegen(datei: DraftFile) = konto.bildEinfuegen(datei)

                override fun formatiertWaehlen(formatiert: Boolean) = konto.formatiertWaehlen(formatiert)

                override fun bilderUebernehmen() = konto.bilderUebernehmen()

                override fun pruefen() = konto.pruefen()

                override fun speichern() = konto.speichern()

                override fun entfernen() = konto.entfernen()

                override fun zurueck() = navigation.zurueck()
            }
        }
    KontoScreen(zustand, aktionen)
}
