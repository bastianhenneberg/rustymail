package de.rustymail.app.postfach

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.AreaFilter
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.quittung
import de.rustymail.app.ui.Texts
import de.rustymail.core.AccountInfo
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Event
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadPage
import de.rustymail.core.ThreadSummary
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class PostfachZustand(
    /** All of them; the drawer lists [shownAccounts]. */
    val konten: List<AccountInfo> = emptyList(),
    val area: AreaFilter = AreaFilter.ALL,
    val kontoId: String? = null,
    val ordner: List<FolderInfo> = emptyList(),
    val ordnerId: String? = null,
    val zeilen: List<ThreadSummary> = emptyList(),
    /** Gibt es ältere Zeilen? Dann die Marke für die nächste Seite. */
    val weitereMarke: String? = null,
    /** Noch nichts zu zeigen. */
    val laedt: Boolean = true,
    /** Ein Abgleich mit dem Server läuft; die Liste steht derweil. */
    val gleichtAb: Boolean = false,
    /** Etwas für die Leiste unten, einmal. */
    val meldung: String? = null,
    /** Ein Umzug, den die Leiste mit „Rückgängig" anbietet, einmal. */
    val quittung: Quittung? = null,
    /** A move or delete the server refuses; the bar offers „Erneut versuchen“. */
    val refused: Event.MoveRefused? = null,
    /** Mit langem Druck gewählte Gespräche; leer heisst: keine Auswahl. */
    val auswahl: Set<String> = emptySet(),
    /** Rows on their way out, by folder: The store may still have them, the list does not show them again. */
    val leaving: Set<Pair<String, String>> = emptySet(),
    /** Gilt, bis ein Ordner gewählt wird. */
    val filter: ListFilter = ListFilter.ALL,
    /** Merkt sich der Kern je Ordner. */
    val sortierung: SortOrder = SortOrder.NEWEST_FIRST,
    /** Beim Server können ältere Mails liegen, die diese Liste nicht kennt. */
    val aeltereBeimServer: Boolean = false,
    /** Ältere Mails vom Server: läuft, wartet, scheiterte. */
    val nachschub: Nachschub = Nachschub.Wartet,
    /** Es kam beim Blättern schon etwas dazu; erst dann ist das Ende eine Zeile wert. */
    val geblaettert: Boolean = false,
    /** Zählt jede Wahl von Ordner, Filter und Sortierung: Eine Antwort auf eine frühere gilt nicht mehr. */
    val listenstand: Int = 0,
    /** Where „Als Spam" moves to, found by the core (also by name); `null`: the account has none. */
    val spamFolder: FolderInfo? = null,
    /** The trash, found the same way; there the list offers „Papierkorb leeren“. */
    val trashFolder: FolderInfo? = null,
    val trashStep: TrashStep = TrashStep.Idle,
    /** Accounts syncing at the press of their button in the drawer. */
    val syncingAccounts: Set<String> = emptySet(),
    /** Why the last press failed, per account; gone with the next sync that works. */
    val syncFailures: Map<String, String> = emptyMap(),
) {
    /** Alles, neueste zuerst: Dann gibt es über die Liste nichts zu sagen. */
    val listeInVorgabe: Boolean get() = filter == ListFilter.ALL && sortierung == SortOrder.NEWEST_FIRST
    val gewaehlterOrdner: FolderInfo? get() = ordner.firstOrNull { it.id == ordnerId }
    val istEntwuerfe: Boolean get() = gewaehlterOrdner?.role == FolderRole.DRAFTS

    /** Without the rows of this folder that are on their way out. */
    fun staying(rows: List<ThreadSummary>) =
        if (leaving.isEmpty()) rows else rows.filter { (ordnerId to it.threadId) !in leaving }

    /** Geänderte Zeilen getauscht, neue dazu — für die Liste in Vorgabe. */
    fun mitGeaenderten(zeilen: List<ThreadSummary>): PostfachZustand {
        val neu = zeilen.associateBy { it.threadId }
        val alt = this.zeilen.map { neu[it.threadId] ?: it }
        val dazu = staying(zeilen).filter { zeile -> alt.none { it.threadId == zeile.threadId } }
        return copy(zeilen = (alt + dazu).sortedByDescending { it.lastMessageAt })
    }
}

/**
 * Konto, Ordner und die Gesprächsliste. Die Liste kommt immer aus dem eigenen
 * Bestand — sofort, ohne Netz —, der Abgleich mit dem Server läuft dahinter
 * und meldet sich über die Ereignisse des Kerns.
 *
 * [zeigen] sagt der Wache, welcher Ordner auf dem Schirm ist: Er wird im
 * kurzen Takt nachgefragt.
 */
@Suppress("LongParameterList") // Tests replace what needs the core's native library, and the files.
class PostfachViewModel(
    private val quelle: KernQuelle,
    ereignisse: Flow<Event>,
    private val zeigen: (kontoId: String, ordnerId: String?) -> Unit,
    quittungen: Flow<Quittung> = emptyFlow(),
    /** The core's `folderForRole`; tests run without the core. */
    private val folderForRole: (List<FolderInfo>, FolderRole) -> FolderInfo? = { _, _ -> null },
    /** What the bars say (receipts, discarded drafts), folder names and the core's error sentences. */
    private val texts: Texts,
    /** The area chosen last on this device. */
    areaAtStart: AreaFilter = AreaFilter.ALL,
    rememberArea: (AreaFilter) -> Unit = {},
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(PostfachZustand(area = areaAtStart))
    val zustand: StateFlow<PostfachZustand> = zustandFluss.asStateFlow()

    /** "Alle · Privat · Geschäftlich" above the accounts. */
    val area = AreaSelection(zustandFluss, rememberArea, ::kontoWaehlen)

    /** Auswahl, Wegräumen, Verschieben, Schlummern, Rückgängig. */
    val umzug =
        Umzuege(zustandFluss, quelle, viewModelScope, texts) {
            // Nach einem Umzug: Liste und Zahlen aus dem eigenen Bestand.
            lokalLesen()
            zaehlen()
        }

    /** Moves and deletes the server refuses. */
    val refusals =
        Refusals(zustandFluss, quelle, viewModelScope, texts) {
            lokalLesen()
            zaehlen()
        }

    val emptyTrash =
        EmptyTrash(zustandFluss, quelle, viewModelScope, texts) {
            lokalLesen()
            zaehlen()
        }

    /** Seen/unread and flagged. */
    val flags =
        ListFlags(zustandFluss, quelle, viewModelScope, texts) {
            lokalLesen()
            zaehlen()
        }

    /** Answering from the list. */
    val reply = ListReply(zustandFluss, quelle, viewModelScope, texts)

    /** Filter und Sortierung. */
    val liste = Listenwahl(zustandFluss, quelle, viewModelScope, texts) { versuchen { lokalLesen(vonVorn = true) } }

    /** Nächste Seiten und ältere Mails vom Server. */
    val blaettern =
        Blaettern(zustandFluss, quelle, viewModelScope, texts) { dazu ->
            lokalLesen(dazu = dazu)
            zaehlen()
        }

    /** "Jetzt abgleichen" at an account in the drawer. */
    val accountSync =
        AccountSync(zustandFluss, quelle, viewModelScope, texts) { accountId ->
            val stand = zustandFluss.value
            if (stand.kontoId == accountId) {
                // Its folder list never came (server away at startup): now it opens as if just chosen.
                if (stand.ordner.isEmpty()) {
                    kontoWaehlen(accountId)
                } else {
                    zustandFluss.rereadFolders(quelle.kern(), accountId, texts, folderForRole)
                }
            }
        }

    init {
        viewModelScope.launch {
            ereignisse.collect {
                refusals.take(it)
                emptyTrash.take(it)
                verarbeiten(it)
            }
        }
        viewModelScope.launch { quittungen.collect { q -> zustandFluss.update { it.copy(quittung = q) } } }
        viewModelScope.launch {
            versuchen {
                val konten = quelle.kern().accounts()
                zustandFluss.update { it.copy(konten = konten) }
                // Ein Druck auf eine Benachrichtigung kann schon ein Konto gewählt haben.
                if (zustandFluss.value.kontoId == null) area.settle()
            }
        }
    }

    fun kontoWaehlen(kontoId: String) {
        zustandFluss.update {
            it.copy(
                kontoId = kontoId,
                ordner = emptyList(),
                ordnerId = null,
                zeilen = emptyList(),
                laedt = true,
                auswahl = emptySet(),
                trashStep = it.trashStep.folderLeft(),
            )
        }
        viewModelScope.launch {
            versuchen {
                val ordner = quelle.kern().benannteOrdner(kontoId, texts::folderName)
                // Another account, or none, chosen meanwhile: these folders are not its own.
                if (zustandFluss.value.kontoId != kontoId) return@versuchen
                zustandFluss.update { it.withFolders(ordner, folderForRole) }
                (ordner.firstOrNull { it.role == FolderRole.INBOX } ?: ordner.firstOrNull())
                    ?.let { ordnerWaehlen(it.id) }
                    ?: zustandFluss.update { it.copy(laedt = false) }
            }
        }
    }

    fun ordnerWaehlen(ordnerId: String) {
        val kontoId = zustandFluss.value.kontoId ?: return
        zustandFluss.update {
            it.copy(
                ordnerId = ordnerId,
                zeilen = emptyList(),
                weitereMarke = null,
                laedt = true,
                auswahl = emptySet(),
                trashStep = it.trashStep.folderLeft(),
                filter = ListFilter.ALL,
                sortierung = SortOrder.NEWEST_FIRST,
                aeltereBeimServer = false,
                nachschub = Nachschub.Wartet,
                geblaettert = false,
                listenstand = it.listenstand + 1,
            )
        }
        zeigen(kontoId, ordnerId)
        viewModelScope.launch {
            versuchen { lokalLesen() }
            abgleichen()
        }
    }

    /** Herunterziehen: jetzt beim Server nachsehen. */
    fun aktualisieren() {
        viewModelScope.launch { abgleichen() }
    }

    /**
     * Zurück aus einem Gespräch, der Schreibmaske oder den Einstellungen:
     * Gelesenes, Gesendetes und geänderte Konten nachziehen.
     */
    fun neuLesen() {
        viewModelScope.launch {
            versuchen {
                val konten = quelle.kern().accounts()
                val vorher = zustandFluss.value.kontoId
                area.reread(konten)
                // Another account opens by itself, and without one there is nothing to read.
                if (zustandFluss.value.kontoId == vorher && konten.any { it.id == vorher }) {
                    lokalLesen()
                    zaehlen()
                }
            }
        }
    }

    fun mehr() = blaettern.mehr()

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    private suspend fun abgleichen() {
        val stand = zustandFluss.value
        val ordnerId = stand.ordnerId ?: return
        zustandFluss.update { it.copy(gleichtAb = true) }
        versuchen {
            val kern = quelle.kern()
            // Erst die eigenen Entwürfe hin, dann die von anderen Geräten her.
            if (stand.istEntwuerfe) stand.kontoId?.let { kern.syncDrafts(it) }
            kern.sync(ordnerId)
            lokalLesen()
            // Die Ordner neu, nicht nur ihre Zahlen: „Schlummern" entsteht beim ersten
            // Schlummern, andere legt ein anderes Gerät an.
            stand.kontoId?.let { zustandFluss.rereadFolders(kern, it, texts, folderForRole) }
            zaehlen()
            // Die Körper der neuesten vorladen, damit das Öffnen nicht auf den
            // Server wartet. Ein Fehler hier ist keiner fürs Lesen.
            viewModelScope.launch {
                try {
                    val geholt = kern.preload(ordnerId, VORLADEN)
                    // An wen eine gesendete Mail ging, steht erst in ihrem Text —
                    // und davon hängt ihr Absenderbild ab. Nicht nach der Rolle
                    // fragen: Ohne SPECIAL-USE hat „Sent“ keine.
                    if (geholt > 0u && zustandFluss.value.ordnerId == ordnerId) lokalLesen()
                } catch (_: CoreException) {
                    // Beim Öffnen wird ohnehin nachgeholt.
                }
            }
        }
        zustandFluss.update { it.copy(gleichtAb = false) }
    }

    /** [vonVorn]: nur die erste Seite — nach einer anderen Wahl ist die Länge der alten Liste egal. */
    private suspend fun lokalLesen(
        vonVorn: Boolean = false,
        dazu: UInt = 0u,
    ) {
        val stand = zustandFluss.value
        val ordnerId = stand.ordnerId ?: return
        val kern = quelle.kern()
        if (stand.istEntwuerfe) {
            zustandFluss.zeigen(stand, ThreadPage(kern.drafts(ordnerId), null), stand.sortierung)
        } else {
            // So viele wie schon gezeigt, damit ein Neulesen nicht zurückblättert.
            // Those on their way out take up places in the store's answer that nobody sees.
            val gezeigt = (stand.zeilen.size + stand.leaving.size).toUInt()
            val anzahl = if (vonVorn) SEITE else maxOf(SEITE, gezeigt) + dazu
            val sortierung = kern.sortOrder(ordnerId)
            val seite = kern.threadList(ordnerId, stand.filter, null, anzahl, null)
            val jetzt = zustandFluss.value
            if (jetzt.listenstand == stand.listenstand && jetzt.zeilen.size > stand.zeilen.size) {
                // Inzwischen weitergeblättert: Diese Antwort nähme die neuen Zeilen wieder weg.
                lokalLesen(dazu = dazu)
            } else {
                zustandFluss.zeigen(stand, seite, sortierung)
            }
        }
    }

    /** Die Zahlen an den Ordnern, aus dem eigenen Bestand. */
    private suspend fun zaehlen() {
        val kontoId = zustandFluss.value.kontoId ?: return
        val zahlen = quelle.kern().countUnread(kontoId)
        zustandFluss.update { stand ->
            stand.copy(ordner = stand.ordner.map { it.copy(unread = zahlen[it.id] ?: it.unread) })
        }
    }

    private suspend fun verarbeiten(ereignis: Event) {
        val stand = zustandFluss.value
        when (ereignis) {
            is Event.SyncFinished -> {
                blaettern.wiederErreichbar(ereignis.folderId)
                accountSync.synced(ereignis.accountId)
                leeresNachladen(ereignis.accountId)
                if (ereignis.changed && ereignis.accountId == stand.kontoId) {
                    versuchen {
                        if (ereignis.folderId == stand.ordnerId) lokalLesen()
                        zaehlen()
                    }
                }
            }

            is Event.RowsChanged -> {
                if (ereignis.folderId == stand.ordnerId) {
                    if (stand.listeInVorgabe) {
                        zustandFluss.update { it.mitGeaenderten(ereignis.rows) }
                    } else {
                        // Ob und wo eine Zeile hingehört, weiss dann nur der Kern.
                        versuchen { lokalLesen() }
                    }
                }
            }

            is Event.RowsGone -> {
                if (ereignis.folderId == stand.ordnerId) {
                    val weg = ereignis.threadIds.toSet()
                    zustandFluss.update { jetzt -> jetzt.copy(zeilen = jetzt.zeilen.filter { it.threadId !in weg }) }
                }
            }

            is Event.AccountHealth -> {
                zustandFluss.update { it.withHealth(ereignis) }
            }

            is Event.FoldersChanged -> {
                versuchen { zustandFluss.rereadFolders(quelle.kern(), ereignis.accountId, texts, folderForRole) }
            }

            is Event.Failure -> {
                zustandFluss.update { it.copy(meldung = ereignis.text) }
            }

            is Event.SyncRunning, is Event.NewMail, is Event.MoveRefused, is Event.TrashProgress,
            -> {
                // MoveRefused: [refusals], TrashProgress: [emptyTrash].
                // Zu sehen ist erst das Ergebnis: AbgleichFertig liest neu.
                // Neue Post ist für die Benachrichtigung (Postmelder).
            }
        }
    }

    private suspend fun versuchen(arbeit: suspend () -> Unit) {
        try {
            arbeit()
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(meldung = texts.coreError(fehler), laedt = false) }
        }
    }

    private companion object {
        const val SEITE = Blaettern.SEITE
        const val VORLADEN = 25u
    }
}

private fun PostfachZustand.withHealth(event: Event.AccountHealth) =
    copy(konten = konten.map { if (it.id == event.accountId) it.copy(health = event.health) else it })

private suspend fun MutableStateFlow<PostfachZustand>.rereadFolders(
    core: CoreInterface,
    accountId: String,
    texts: Texts,
    folderForRole: (List<FolderInfo>, FolderRole) -> FolderInfo?,
) {
    if (value.kontoId != accountId) return
    val folders = core.benannteOrdner(accountId, texts::folderName)
    update {
        // Another account chosen meanwhile: these folders are not its own.
        if (it.kontoId == accountId) it.withFolders(folders, folderForRole) else it
    }
}

private fun PostfachZustand.withFolders(
    folders: List<FolderInfo>,
    folderForRole: (List<FolderInfo>, FolderRole) -> FolderInfo?,
) = copy(
    ordner = folders,
    spamFolder = folderForRole(folders, FolderRole.SPAM),
    trashFolder = folderForRole(folders, FolderRole.TRASH),
)

/** Die Ordner eines Kontos, sortiert und so benannt, wie die Liste sie zeigt. */
internal suspend fun CoreInterface.benannteOrdner(
    kontoId: String,
    anzeigename: (FolderInfo) -> String,
) = sortiert(folders(kontoId)).map { it.copy(label = anzeigename(it)) }

/** Erst die Systemordner in fester Folge, dann die eigenen nach Namen. */
internal fun sortiert(ordner: List<FolderInfo>): List<FolderInfo> {
    val folge =
        listOf(
            FolderRole.INBOX,
            FolderRole.SNOOZED,
            FolderRole.DRAFTS,
            FolderRole.SENT,
            FolderRole.ARCHIVE,
            FolderRole.SPAM,
            FolderRole.TRASH,
            FolderRole.OTHER,
        )
    return ordner.sortedWith(
        compareBy<FolderInfo> { folge.indexOf(it.role) }.thenBy { it.label.lowercase() },
    )
}

/** Zeigt [seite] — wenn seit der Frage ([gefragt]) weder Ordner noch Filter noch Sortierung gewechselt wurden. */
private fun MutableStateFlow<PostfachZustand>.zeigen(
    gefragt: PostfachZustand,
    seite: ThreadPage,
    sortierung: SortOrder,
) = update {
    if (it.listenstand != gefragt.listenstand) {
        it
    } else {
        it.copy(
            // The store may be behind what one just did.
            zeilen = it.staying(seite.rows),
            weitereMarke = seite.nextCursor,
            sortierung = sortierung,
            aeltereBeimServer = seite.olderAtServer,
            nachschub = if (it.nachschub == Nachschub.Wartet) Nachschub.Bereit else it.nachschub,
            laedt = false,
        )
    }
}

/**
 * Liess sich das gezeigte Konto nicht öffnen (schon die Ordnerliste scheiterte)
 * und kommt der Hintergrund jetzt durch: nachladen, statt auf einen Kontowechsel
 * zu warten (#1942).
 */
private fun PostfachViewModel.leeresNachladen(kontoId: String) {
    val stand = zustand.value
    if (stand.kontoId == kontoId && stand.ordner.isEmpty() && !stand.laedt) kontoWaehlen(kontoId)
}

/** Der Eingang, auf den eine Benachrichtigung zeigt — samt seinem Konto. */
fun PostfachViewModel.eingangZeigen(
    kontoId: String,
    ordnerId: String,
) {
    val stand = zustand.value
    when {
        stand.kontoId != kontoId -> kontoWaehlen(kontoId)
        stand.ordnerId != ordnerId -> ordnerWaehlen(ordnerId)
        else -> neuLesen()
    }
}
