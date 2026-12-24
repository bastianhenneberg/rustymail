package de.rustymail.app.kern

import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import de.rustymail.core.Event
import de.rustymail.core.NewMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Ungesehene neue Post eines Kontos: daraus wird eine Benachrichtigung. */
data class Gemeldet(
    val kontoId: String,
    val ordnerId: String,
    val nachrichten: List<NewMessage>,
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
        nachrichten.singleOrNull()?.let { Postziel(kontoId, ordnerId, it.threadId, it.subject) }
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
 * Meldet neue Post im Eingang, solange die App nicht vorn ist: weil sie im
 * Hintergrund noch läuft (`Wache`) oder weil ein Push sie geweckt hat (`push/`).
 * Die Auswahl, was neu ist, trifft der Kern (`Ereignis.NeuePost`): kein
 * Altbestand, kein Erstabgleich, nichts nur Gelesenes oder Markiertes.
 *
 * Was ungesehen ist, sammelt sich je Konto: Android ersetzt eine
 * Benachrichtigung mit gleicher Kennung, aus „1“ wird „3 neue Nachrichten“.
 * Kommt die App nach vorn, ist alles gesehen — die Liste zeigt es.
 */
class Postmelder(
    private val texts: Texts,
    private val einstellung: Benachrichtigungen,
    private val anzeige: Anzeige,
    private val vorn: () -> Boolean,
    /** Der Name des Kontos, wenn es mehrere gibt; sonst `null`. */
    private val kontoName: suspend (String) -> String?,
) {
    private val ungesehen = linkedMapOf<String, Gemeldet>()
    private val inOrder = Mutex()

    /** Ob Android der App Benachrichtigungen erlaubt. */
    val darfMelden: Boolean get() = anzeige.erlaubt

    /** Ob die Wache im Hintergrund weiter beobachten soll. */
    val wach: Boolean get() = einstellung.an.value && anzeige.erlaubt

    fun hoeren(
        ereignisse: Flow<Event>,
        bereich: CoroutineScope,
    ) {
        bereich.launch { ereignisse.filterIsInstance<Event.NewMail>().collect(::melden) }
    }

    suspend fun melden(neu: Event.NewMail) = inOrder.withLock { zeigen(neu) }

    /**
     * Waits until what the core has reported so far is on the screen. Call it
     * on the main thread, where the events arrive too: they are in line before
     * this. A job may only end afterwards, or Android freezes the app first.
     */
    suspend fun settle() = inOrder.withLock { }

    private suspend fun zeigen(neu: Event.NewMail) {
        if (!einstellung.an.value || vorn() || !anzeige.erlaubt) return
        val vorher = ungesehen[neu.accountId]?.nachrichten.orEmpty()
        val bekannt = vorher.map { it.localId }.toSet()
        val gemeldet =
            Gemeldet(neu.accountId, neu.folderId, vorher + neu.messages.filter { it.localId !in bekannt })
        ungesehen[neu.accountId] = gemeldet
        val (ueberschrift, text) = meldung(texts, kontoName(neu.accountId), gemeldet.nachrichten)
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
            texts: Texts,
            konto: String?,
            nachrichten: List<NewMessage>,
        ): Pair<String, String> {
            val ueberschrift: String
            val text: String
            val eine = nachrichten.singleOrNull()
            if (eine != null) {
                ueberschrift = eine.from
                text = betreff(texts, eine)
            } else {
                ueberschrift = texts.plural(R.plurals.new_messages_count, nachrichten.size, nachrichten.size)
                val zeilen = nachrichten.take(ZEILEN).map { "${it.from}: ${betreff(texts, it)}" }
                val rest = nachrichten.size - ZEILEN
                val more = if (rest > 0) listOf(texts.plural(R.plurals.and_more, rest, rest)) else emptyList()
                text = (zeilen + more).joinToString("\n")
            }
            return (if (konto != null) "$ueberschrift · $konto" else ueberschrift) to text
        }

        private fun betreff(
            texts: Texts,
            nachricht: NewMessage,
        ) = nachricht.subject.ifBlank { texts.get(R.string.no_subject_notification) }
    }
}
