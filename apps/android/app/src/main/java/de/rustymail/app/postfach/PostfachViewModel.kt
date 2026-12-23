package de.rustymail.app.postfach

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.kern.quittung
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.Sortierung
import de.rustymail.kern.ThreadSeite
import de.rustymail.kern.ThreadZeile
import de.rustymail.kern.ordnerAnzeigename
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class PostfachZustand(
    val konten: List<KontoAnsicht> = emptyList(),
    val kontoId: String? = null,
    val ordner: List<OrdnerAnsicht> = emptyList(),
    val ordnerId: String? = null,
    val zeilen: List<ThreadZeile> = emptyList(),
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
    /** Mit langem Druck gewählte Gespräche; leer heisst: keine Auswahl. */
    val auswahl: Set<String> = emptySet(),
    /** Gilt, bis ein Ordner gewählt wird. */
    val filter: Listenfilter = Listenfilter.ALLE,
    /** Merkt sich der Kern je Ordner. */
    val sortierung: Sortierung = Sortierung.NEUESTE_ZUERST,
    /** Beim Server können ältere Mails liegen, die diese Liste nicht kennt. */
    val aeltereBeimServer: Boolean = false,
    /** Ältere Mails vom Server: läuft, wartet, scheiterte. */
    val nachschub: Nachschub = Nachschub.Wartet,
    /** Es kam beim Blättern schon etwas dazu; erst dann ist das Ende eine Zeile wert. */
    val geblaettert: Boolean = false,
    /** Zählt jede Wahl von Ordner, Filter und Sortierung: Eine Antwort auf eine frühere gilt nicht mehr. */
    val listenstand: Int = 0,
    /** Where „Als Spam" moves to, found by the core (also by name); `null`: the account has none. */
    val spamFolder: OrdnerAnsicht? = null,
) {
    /** Alles, neueste zuerst: Dann gibt es über die Liste nichts zu sagen. */
    val listeInVorgabe: Boolean get() = filter == Listenfilter.ALLE && sortierung == Sortierung.NEUESTE_ZUERST
    val gewaehlterOrdner: OrdnerAnsicht? get() = ordner.firstOrNull { it.id == ordnerId }
    val istEntwuerfe: Boolean get() = gewaehlterOrdner?.rolle == Ordnerrolle.ENTWUERFE

    /** Geänderte Zeilen getauscht, neue dazu — für die Liste in Vorgabe. */
    fun mitGeaenderten(zeilen: List<ThreadZeile>): PostfachZustand {
        val neu = zeilen.associateBy { it.threadId }
        val alt = this.zeilen.map { neu[it.threadId] ?: it }
        val dazu = zeilen.filter { zeile -> alt.none { it.threadId == zeile.threadId } }
        return copy(zeilen = (alt + dazu).sortedByDescending { it.letzteNachrichtAm })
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
class PostfachViewModel(
    private val quelle: KernQuelle,
    ereignisse: Flow<Ereignis>,
    private val zeigen: (kontoId: String, ordnerId: String?) -> Unit,
    quittungen: Flow<Quittung> = emptyFlow(),
    /** Wie ein Ordner heisst — der Kern nennt Systemordner einheitlich, wie auf dem Desktop. */
    private val anzeigename: (OrdnerAnsicht) -> String = { ordnerAnzeigename(it.rolle, it.beschriftung) },
    /** The core's `folderForRole(…, SPAM)`; tests run without the core. */
    private val spamFolder: (List<OrdnerAnsicht>) -> OrdnerAnsicht? = { null },
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(PostfachZustand())
    val zustand: StateFlow<PostfachZustand> = zustandFluss.asStateFlow()

    /** Auswahl, Wegräumen, Verschieben, Schlummern, Rückgängig. */
    val umzug =
        Umzuege(zustandFluss, quelle, viewModelScope) {
            // Nach einem Umzug: Liste und Zahlen aus dem eigenen Bestand.
            lokalLesen()
            zaehlen()
        }

    /** Seen/unread and flagged. */
    val flags =
        ListFlags(zustandFluss, quelle, viewModelScope) {
            lokalLesen()
            zaehlen()
        }

    /** Filter und Sortierung. */
    val liste = Listenwahl(zustandFluss, quelle, viewModelScope) { versuchen { lokalLesen(vonVorn = true) } }

    /** Nächste Seiten und ältere Mails vom Server. */
    val blaettern =
        Blaettern(zustandFluss, quelle, viewModelScope) { dazu ->
            lokalLesen(dazu = dazu)
            zaehlen()
        }

    init {
        viewModelScope.launch { ereignisse.collect(::verarbeiten) }
        viewModelScope.launch { quittungen.collect { q -> zustandFluss.update { it.copy(quittung = q) } } }
        viewModelScope.launch {
            versuchen {
                val konten = quelle.kern().konten()
                zustandFluss.update { it.copy(konten = konten) }
                // Ein Druck auf eine Benachrichtigung kann schon ein Konto gewählt haben.
                if (zustandFluss.value.kontoId == null) konten.firstOrNull()?.let { kontoWaehlen(it.id) }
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
            )
        }
        viewModelScope.launch {
            versuchen {
                val ordner = quelle.kern().benannteOrdner(kontoId, anzeigename)
                zustandFluss.update { it.copy(ordner = ordner, spamFolder = spamFolder(ordner)) }
                (ordner.firstOrNull { it.rolle == Ordnerrolle.EINGANG } ?: ordner.firstOrNull())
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
                filter = Listenfilter.ALLE,
                sortierung = Sortierung.NEUESTE_ZUERST,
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
                val konten = quelle.kern().konten()
                val vorher = zustandFluss.value
                zustandFluss.update { it.copy(konten = konten) }
                val gewaehlt = konten.firstOrNull { it.id == vorher.kontoId }
                when {
                    gewaehlt == null -> {
                        konten.firstOrNull()?.let { kontoWaehlen(it.id) }
                    }

                    else -> {
                        lokalLesen()
                        zaehlen()
                    }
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
            if (stand.istEntwuerfe) stand.kontoId?.let { kern.entwuerfeAbgleichen(it) }
            kern.abgleichen(ordnerId)
            lokalLesen()
            // Die Ordner neu, nicht nur ihre Zahlen: „Schlummern" entsteht beim ersten
            // Schlummern, andere legt ein anderes Gerät an.
            stand.kontoId?.let { konto ->
                val ordner = kern.benannteOrdner(konto, anzeigename)
                zustandFluss.update { it.copy(ordner = ordner, spamFolder = spamFolder(ordner)) }
            }
            zaehlen()
            // Die Körper der neuesten vorladen, damit das Öffnen nicht auf den
            // Server wartet. Ein Fehler hier ist keiner fürs Lesen.
            viewModelScope.launch {
                try {
                    val geholt = kern.vorladen(ordnerId, VORLADEN)
                    // An wen eine gesendete Mail ging, steht erst in ihrem Text —
                    // und davon hängt ihr Absenderbild ab. Nicht nach der Rolle
                    // fragen: Ohne SPECIAL-USE hat „Sent“ keine.
                    if (geholt > 0u && zustandFluss.value.ordnerId == ordnerId) lokalLesen()
                } catch (_: Fehler) {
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
            zustandFluss.zeigen(stand, ThreadSeite(kern.entwuerfe(ordnerId), null), stand.sortierung)
        } else {
            // So viele wie schon gezeigt, damit ein Neulesen nicht zurückblättert.
            val anzahl = if (vonVorn) SEITE else maxOf(SEITE, stand.zeilen.size.toUInt()) + dazu
            val sortierung = kern.sortierung(ordnerId)
            val seite = kern.gespraechsliste(ordnerId, stand.filter, null, anzahl, null)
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
        val zahlen = quelle.kern().ungelesenZaehlen(kontoId)
        zustandFluss.update { stand ->
            stand.copy(ordner = stand.ordner.map { it.copy(ungelesen = zahlen[it.id] ?: it.ungelesen) })
        }
    }

    private suspend fun verarbeiten(ereignis: Ereignis) {
        val stand = zustandFluss.value
        when (ereignis) {
            is Ereignis.AbgleichFertig -> {
                blaettern.wiederErreichbar(ereignis.ordnerId)
                leeresNachladen(ereignis.kontoId)
                if (ereignis.geaendert && ereignis.kontoId == stand.kontoId) {
                    versuchen {
                        if (ereignis.ordnerId == stand.ordnerId) lokalLesen()
                        zaehlen()
                    }
                }
            }

            is Ereignis.ZeilenGeaendert -> {
                if (ereignis.ordnerId == stand.ordnerId) {
                    if (stand.listeInVorgabe) {
                        zustandFluss.update { it.mitGeaenderten(ereignis.zeilen) }
                    } else {
                        // Ob und wo eine Zeile hingehört, weiss dann nur der Kern.
                        versuchen { lokalLesen() }
                    }
                }
            }

            is Ereignis.ZeilenWeg -> {
                if (ereignis.ordnerId == stand.ordnerId) {
                    val weg = ereignis.threadIds.toSet()
                    zustandFluss.update { jetzt -> jetzt.copy(zeilen = jetzt.zeilen.filter { it.threadId !in weg }) }
                }
            }

            is Ereignis.KontoZustand -> {
                zustandFluss.update { jetzt ->
                    jetzt.copy(
                        konten =
                            jetzt.konten.map {
                                if (it.id == ereignis.kontoId) it.copy(gesundheit = ereignis.gesundheit) else it
                            },
                    )
                }
            }

            is Ereignis.Stoerung -> {
                zustandFluss.update { it.copy(meldung = ereignis.text) }
            }

            is Ereignis.AbgleichLaeuft, is Ereignis.NeuePost -> {
                // Zu sehen ist erst das Ergebnis: AbgleichFertig liest neu.
                // Neue Post ist für die Benachrichtigung (Postmelder).
            }
        }
    }

    private suspend fun versuchen(arbeit: suspend () -> Unit) {
        try {
            arbeit()
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(meldung = fehler.alsMeldung(), laedt = false) }
        }
    }

    private companion object {
        const val SEITE = Blaettern.SEITE
        const val VORLADEN = 25u
    }
}

/** Die Ordner eines Kontos, sortiert und so benannt, wie die Liste sie zeigt. */
private suspend fun KernInterface.benannteOrdner(
    kontoId: String,
    anzeigename: (OrdnerAnsicht) -> String,
) = sortiert(ordner(kontoId)).map { it.copy(beschriftung = anzeigename(it)) }

/** Erst die Systemordner in fester Folge, dann die eigenen nach Namen. */
internal fun sortiert(ordner: List<OrdnerAnsicht>): List<OrdnerAnsicht> {
    val folge =
        listOf(
            Ordnerrolle.EINGANG,
            Ordnerrolle.SCHLUMMERN,
            Ordnerrolle.ENTWUERFE,
            Ordnerrolle.GESENDET,
            Ordnerrolle.ARCHIV,
            Ordnerrolle.SPAM,
            Ordnerrolle.PAPIERKORB,
            Ordnerrolle.SONSTIGER,
        )
    return ordner.sortedWith(
        compareBy<OrdnerAnsicht> { folge.indexOf(it.rolle) }.thenBy { it.beschriftung.lowercase() },
    )
}

/** Zeigt [seite] — wenn seit der Frage ([gefragt]) weder Ordner noch Filter noch Sortierung gewechselt wurden. */
private fun MutableStateFlow<PostfachZustand>.zeigen(
    gefragt: PostfachZustand,
    seite: ThreadSeite,
    sortierung: Sortierung,
) = update {
    if (it.listenstand != gefragt.listenstand) {
        it
    } else {
        it.copy(
            zeilen = seite.zeilen,
            weitereMarke = seite.weitereMarke,
            sortierung = sortierung,
            aeltereBeimServer = seite.aeltereBeimServer,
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
