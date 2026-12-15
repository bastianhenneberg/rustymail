package de.rustymail.app.kern

import de.rustymail.kern.Ereignis
import de.rustymail.kern.NeueNachricht
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.launch

/** Ungesehene neue Post eines Kontos: daraus wird eine Benachrichtigung. */
data class Gemeldet(
    val kontoId: String,
    val ordnerId: String,
    val nachrichten: List<NeueNachricht>,
)

/** Wohin der Druck auf eine Benachrichtigung führt; [threadId] nur bei einer Nachricht. */
data class Postziel(
    val kontoId: String,
    val ordnerId: String,
    val threadId: String? = null,
    val betreff: String = "",
)

val Gemeldet.ziel: Postziel
    get() =
        nachrichten.singleOrNull()?.let { Postziel(kontoId, ordnerId, it.threadId, it.betreff) }
            ?: Postziel(kontoId, ordnerId)

/** Wo die Benachrichtigungen erscheinen. In den Tests eine Attrappe. */
interface Anzeige {
    /** Darf die App überhaupt melden (Erlaubnis, Schalter des Systems)? */
    val erlaubt: Boolean

    /** Zeigt [gemeldet] — eine Benachrichtigung je Konto, die vorige wird ersetzt. */
    fun zeigen(
        gemeldet: Gemeldet,
        ueberschrift: String,
        text: String,
    )

    /** Nimmt alle Benachrichtigungen der App weg. */
    fun wegnehmen()
}

/**
 * Meldet neue Post im Eingang, solange die App läuft, aber nicht vorn ist.
 * Die Auswahl, was neu ist, trifft der Kern (`Ereignis.NeuePost`): kein
 * Altbestand, kein Erstabgleich, nichts nur Gelesenes oder Markiertes.
 *
 * Was ungesehen ist, sammelt sich je Konto: Android ersetzt eine
 * Benachrichtigung mit gleicher Kennung, aus „1“ wird „3 neue Nachrichten“.
 * Kommt die App nach vorn, ist alles gesehen — die Liste zeigt es.
 */
class Postmelder(
    private val einstellung: Benachrichtigungen,
    private val anzeige: Anzeige,
    private val vorn: () -> Boolean,
    /** Der Name des Kontos, wenn es mehrere gibt; sonst `null`. */
    private val kontoName: suspend (String) -> String?,
) {
    private val ungesehen = linkedMapOf<String, Gemeldet>()

    /** Ob Android der App Benachrichtigungen erlaubt. */
    val darfMelden: Boolean get() = anzeige.erlaubt

    /** Ob die Wache im Hintergrund weiter beobachten soll. */
    val wach: Boolean get() = einstellung.an.value && anzeige.erlaubt

    fun hoeren(
        ereignisse: Flow<Ereignis>,
        bereich: CoroutineScope,
    ) {
        bereich.launch { ereignisse.filterIsInstance<Ereignis.NeuePost>().collect(::melden) }
    }

    suspend fun melden(neu: Ereignis.NeuePost) {
        if (!einstellung.an.value || vorn() || !anzeige.erlaubt) return
        val vorher = ungesehen[neu.kontoId]?.nachrichten.orEmpty()
        val bekannt = vorher.map { it.nachrichtId }.toSet()
        val gemeldet =
            Gemeldet(neu.kontoId, neu.ordnerId, vorher + neu.nachrichten.filter { it.nachrichtId !in bekannt })
        ungesehen[neu.kontoId] = gemeldet
        val (ueberschrift, text) = meldung(kontoName(neu.kontoId), gemeldet.nachrichten)
        anzeige.zeigen(gemeldet, ueberschrift, text)
    }

    /** Die App ist vorn: Alles ist gesehen. */
    fun gesehen() {
        ungesehen.clear()
        anzeige.wegnehmen()
    }

    companion object {
        /** So viele Zeilen „Absender: Betreff“ nennt eine Sammelmeldung. */
        const val ZEILEN = 3

        /**
         * Überschrift und Text: bei einer Nachricht Absender und Betreff, bei
         * mehreren „N neue Nachrichten“ und die ersten [ZEILEN]. Wie auf dem
         * Desktop (`benachrichtigung::meldung`).
         */
        fun meldung(
            konto: String?,
            nachrichten: List<NeueNachricht>,
        ): Pair<String, String> {
            val ueberschrift: String
            val text: String
            val eine = nachrichten.singleOrNull()
            if (eine != null) {
                ueberschrift = eine.von
                text = betreff(eine)
            } else {
                ueberschrift = "${nachrichten.size} neue Nachrichten"
                val zeilen = nachrichten.take(ZEILEN).map { "${it.von}: ${betreff(it)}" }
                val rest = nachrichten.size - ZEILEN
                text = (if (rest > 0) zeilen + "… und $rest weitere" else zeilen).joinToString("\n")
            }
            return (if (konto != null) "$ueberschrift · $konto" else ueberschrift) to text
        }

        private fun betreff(nachricht: NeueNachricht) = nachricht.betreff.ifBlank { "(kein Betreff)" }
    }
}
