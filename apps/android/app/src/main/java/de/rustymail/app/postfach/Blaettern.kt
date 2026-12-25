package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Wie es um ältere Mails vom Server steht. */
sealed interface Nachschub {
    /** Die Liste ist noch nicht gelesen; was dasteht, gehört zur alten Wahl. */
    data object Wartet : Nachschub

    data object Bereit : Nachschub

    data object Laeuft : Nachschub

    /** Der letzte brachte keine neue Zeile: alles gehörte zu Gesprächen, die schon dastehen. */
    data object AufKnopfdruck : Nachschub

    data object Offline : Nachschub

    data class Gescheitert(
        val grund: String,
    ) : Nachschub
}

/** Was unter der letzten Zeile steht. */
enum class Listenende { LAEDT, KNOPF, OFFLINE, FEHLER, ALLES }

/**
 * Von allein holt die Liste nur in „Neueste zuerst" ohne Filter nach. Bei
 * „Älteste zuerst" gehört das Nachgeholte an den Anfang, und ein Filter, der
 * nichts findet, zöge sonst den ganzen Ordner herunter; dort steht ein Knopf
 * über der Liste.
 */
internal val PostfachZustand.listenende: Listenende?
    get() {
        val vonAllein = listeInVorgabe && !istEntwuerfe
        if (laedt || !vonAllein || weitereMarke != null) return null
        return when (nachschub) {
            Nachschub.Wartet -> null
            Nachschub.Laeuft -> Listenende.LAEDT
            else -> if (aeltereBeimServer) stand(nachschub) else Listenende.ALLES.takeIf { geblaettert }
        }
    }

private fun stand(nachschub: Nachschub) =
    when (nachschub) {
        Nachschub.Offline -> Listenende.OFFLINE
        Nachschub.AufKnopfdruck -> Listenende.KNOPF
        is Nachschub.Gescheitert -> Listenende.FEHLER
        else -> Listenende.LAEDT
    }

/**
 * Die Liste bis zur ältesten Mail des Ordners (#11666): erst seitenweise aus
 * dem eigenen Bestand, dann vom Server. [lesen] liest die gezeigte Liste neu,
 * um so viele Zeilen länger.
 */
class Blaettern(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val texts: Texts,
    private val lesen: suspend (dazu: UInt) -> Unit,
) {
    /**
     * Für welche Liste und ab welcher Marke gerade eine Seite unterwegs ist.
     * Mit Marke: Liest ein Abgleich die Liste neu, wird die alte Seite
     * verworfen, und die neue darf nicht auf sie warten.
     */
    private var unterwegs: Pair<Int, String>? = null

    /** Das Ende der Liste ist in Sicht. */
    fun mehr() {
        val stand = zustandFluss.value
        when {
            stand.weitereMarke != null -> naechsteSeite(stand, stand.weitereMarke)
            stand.nachschub == Nachschub.Bereit && stand.listenende == Listenende.LAEDT -> aeltereHolen()
        }
    }

    private fun naechsteSeite(
        stand: PostfachZustand,
        marke: String,
    ) {
        val ordnerId = stand.ordnerId
        val diese = stand.listenstand to marke
        // Entwürfe kommen auf einmal; eine laufende Seite wird nicht doppelt geholt.
        if (ordnerId == null || stand.istEntwuerfe || unterwegs == diese) return
        unterwegs = diese
        bereich.launch {
            try {
                val seite = quelle.kern().threadList(ordnerId, stand.filter, marke, SEITE, null)
                zustandFluss.update { jetzt ->
                    // Inzwischen neu gelesen, und sie endet woanders: Angehängt fehlten dazwischen Zeilen.
                    if (jetzt.listenstand != stand.listenstand || jetzt.weitereMarke != marke) return@update jetzt
                    val schon = jetzt.zeilen.map { it.threadId }.toSet()
                    jetzt.copy(
                        zeilen = jetzt.zeilen + jetzt.staying(seite.rows).filter { it.threadId !in schon },
                        weitereMarke = seite.nextCursor,
                        geblaettert = true,
                    )
                }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
            }
            if (unterwegs == diese) unterwegs = null
        }
    }

    /** Die nächsten älteren Mails vom Server. */
    fun aeltereHolen() {
        val stand = zustandFluss.value
        val ordnerId = stand.ordnerId ?: return
        if (stand.nachschub == Nachschub.Laeuft) return
        zustandFluss.update { it.copy(nachschub = Nachschub.Laeuft) }
        bereich.launch {
            val danach =
                try {
                    quelle.kern().backfillOlder(ordnerId)
                    val vorher = zustandFluss.value.zeilen.size
                    // Ganz neu: Eine alte Mail kann auch in ein Gespräch fallen, das schon dasteht.
                    if (gilt(stand)) lesen(SEITE)
                    if (zustandFluss.value.zeilen.size > vorher) Nachschub.Bereit else Nachschub.AufKnopfdruck
                } catch (_: CoreException.Unreachable) {
                    Nachschub.Offline
                } catch (fehler: CoreException) {
                    Nachschub.Gescheitert(texts.coreError(fehler))
                }
            zustandFluss.update {
                if (it.listenstand == stand.listenstand) it.copy(nachschub = danach, geblaettert = true) else it
            }
        }
    }

    private fun gilt(gefragt: PostfachZustand) = zustandFluss.value.listenstand == gefragt.listenstand

    /** Ein Abgleich dieses Ordners ist gelungen, der Server also wieder da. */
    fun wiederErreichbar(ordnerId: String) =
        zustandFluss.update {
            val wieder = it.ordnerId == ordnerId && it.nachschub == Nachschub.Offline
            if (wieder) it.copy(nachschub = Nachschub.Bereit) else it
        }

    companion object {
        const val SEITE = 50u
    }
}
