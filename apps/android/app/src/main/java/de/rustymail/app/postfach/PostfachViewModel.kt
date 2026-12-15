package de.rustymail.app.postfach

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.ThreadZeile
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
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
) {
    val gewaehlterOrdner: OrdnerAnsicht? get() = ordner.firstOrNull { it.id == ordnerId }
    val istEntwuerfe: Boolean get() = gewaehlterOrdner?.rolle == Ordnerrolle.ENTWUERFE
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
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(PostfachZustand())
    val zustand: StateFlow<PostfachZustand> = zustandFluss.asStateFlow()

    private var blaettert = false

    init {
        viewModelScope.launch { ereignisse.collect(::verarbeiten) }
        viewModelScope.launch {
            versuchen {
                val konten = quelle.kern().konten()
                zustandFluss.update { it.copy(konten = konten) }
                konten.firstOrNull()?.let { kontoWaehlen(it.id) }
            }
        }
    }

    fun kontoWaehlen(kontoId: String) {
        zustandFluss.update {
            it.copy(kontoId = kontoId, ordner = emptyList(), ordnerId = null, zeilen = emptyList(), laedt = true)
        }
        viewModelScope.launch {
            versuchen {
                val ordner = sortiert(quelle.kern().ordner(kontoId))
                zustandFluss.update { it.copy(ordner = ordner) }
                (ordner.firstOrNull { it.rolle == Ordnerrolle.EINGANG } ?: ordner.firstOrNull())
                    ?.let { ordnerWaehlen(it.id) }
                    ?: zustandFluss.update { it.copy(laedt = false) }
            }
        }
    }

    fun ordnerWaehlen(ordnerId: String) {
        val kontoId = zustandFluss.value.kontoId ?: return
        zustandFluss.update { it.copy(ordnerId = ordnerId, zeilen = emptyList(), weitereMarke = null, laedt = true) }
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

    /** Zurück aus einem Gespräch oder der Schreibmaske: Gelesenes und Gesendetes nachziehen. */
    fun neuLesen() {
        viewModelScope.launch {
            versuchen {
                lokalLesen()
                zaehlen()
            }
        }
    }

    /** Das Ende der Liste ist in Sicht: die nächste Seite. */
    fun mehr() {
        val stand = zustandFluss.value
        // Entwürfe kommen auf einmal; eine laufende Seite wird nicht doppelt geholt.
        val marke = stand.weitereMarke?.takeUnless { blaettert || stand.istEntwuerfe }
        val ordnerId = stand.ordnerId
        if (marke == null || ordnerId == null) return
        blaettert = true
        viewModelScope.launch {
            versuchen {
                val seite = quelle.kern().threads(ordnerId, marke, SEITE)
                zustandFluss.update { jetzt ->
                    if (jetzt.ordnerId != ordnerId) return@update jetzt
                    val schon = jetzt.zeilen.map { it.threadId }.toSet()
                    jetzt.copy(
                        zeilen = jetzt.zeilen + seite.zeilen.filter { it.threadId !in schon },
                        weitereMarke = seite.weitereMarke,
                    )
                }
            }
            blaettert = false
        }
    }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    private suspend fun abgleichen() {
        val stand = zustandFluss.value
        val ordnerId = stand.ordnerId ?: return
        zustandFluss.update { it.copy(gleichtAb = true) }
        versuchen {
            val kern = quelle.kern()
            if (stand.istEntwuerfe) stand.kontoId?.let { kern.entwuerfeAbgleichen(it) } else kern.abgleichen(ordnerId)
            lokalLesen()
            zaehlen()
            // Die Körper der neuesten vorladen, damit das Öffnen nicht auf den
            // Server wartet. Ein Fehler hier ist keiner fürs Lesen.
            viewModelScope.launch {
                try {
                    kern.vorladen(ordnerId, VORLADEN)
                } catch (_: Fehler) {
                    // Beim Öffnen wird ohnehin nachgeholt.
                }
            }
        }
        zustandFluss.update { it.copy(gleichtAb = false) }
    }

    private suspend fun lokalLesen() {
        val stand = zustandFluss.value
        val ordnerId = stand.ordnerId ?: return
        val kern = quelle.kern()
        if (stand.istEntwuerfe) {
            zustandFluss.zeigen(ordnerId, kern.entwuerfe(ordnerId), weitereMarke = null)
        } else {
            // So viele wie schon gezeigt, damit ein Neulesen nicht zurückblättert.
            val anzahl = maxOf(SEITE, stand.zeilen.size.toUInt())
            val seite = kern.threads(ordnerId, null, anzahl)
            zustandFluss.zeigen(ordnerId, seite.zeilen, seite.weitereMarke)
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
                if (ereignis.geaendert && ereignis.kontoId == stand.kontoId) {
                    versuchen {
                        if (ereignis.ordnerId == stand.ordnerId) lokalLesen()
                        zaehlen()
                    }
                }
            }

            is Ereignis.ZeilenGeaendert -> {
                if (ereignis.ordnerId == stand.ordnerId) {
                    val neu = ereignis.zeilen.associateBy { it.threadId }
                    zustandFluss.update { jetzt ->
                        val alt = jetzt.zeilen.map { neu[it.threadId] ?: it }
                        val dazu = ereignis.zeilen.filter { zeile -> alt.none { it.threadId == zeile.threadId } }
                        jetzt.copy(zeilen = (alt + dazu).sortedByDescending { it.letzteNachrichtAm })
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

            is Ereignis.AbgleichLaeuft -> {
                // Zu sehen ist erst das Ergebnis: AbgleichFertig liest neu.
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
        const val SEITE = 50u
        const val VORLADEN = 25u
    }
}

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

/** Zeigt [zeilen] — wenn [ordnerId] inzwischen nicht gewechselt wurde. */
private fun MutableStateFlow<PostfachZustand>.zeigen(
    ordnerId: String,
    zeilen: List<ThreadZeile>,
    weitereMarke: String?,
) = update {
    if (it.ordnerId == ordnerId) it.copy(zeilen = zeilen, weitereMarke = weitereMarke, laedt = false) else it
}
