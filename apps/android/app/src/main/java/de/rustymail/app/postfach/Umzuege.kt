package de.rustymail.app.postfach

import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.Ziel
import de.rustymail.app.kern.quittung
import de.rustymail.app.kern.snoozeReceipt
import de.rustymail.app.kern.umziehen
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.wannLesbar
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZonedDateTime

/**
 * Was mit gewählten oder gewischten Gesprächen geschieht: Die Zeilen gehen
 * sofort, der Kern erledigt den Rest über seine Warteschlange, und die
 * Quittung kommt als „Rückgängig" in die Leiste.
 */
class Umzuege(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val texts: Texts,
    private val neuLesen: suspend () -> Unit,
) {
    /** Langer Druck oder Antippen während einer Auswahl. */
    fun auswahlWechseln(threadId: String) =
        zustandFluss.update {
            it.copy(auswahl = if (threadId in it.auswahl) it.auswahl - threadId else it.auswahl + threadId)
        }

    fun auswahlAufheben() = zustandFluss.update { it.copy(auswahl = emptySet()) }

    /** Ins Archiv oder in den Papierkorb — mit Rückgängig, wo das Konto die Ordner hat. */
    fun wegraeumen(
        threadIds: List<String>,
        ziel: Ziel,
    ) = umziehenMit(threadIds) { kern, ordnerId -> kern.umziehen(texts, ordnerId, threadIds, ziel) }

    fun verschieben(
        threadIds: List<String>,
        nachOrdnerId: String,
    ) {
        val name =
            zustandFluss.value.ordner
                .firstOrNull { it.id == nachOrdnerId }
                ?.label ?: texts.get(R.string.folder_elsewhere)
        umziehenMit(threadIds) { kern, ordnerId ->
            quittung(texts, kern.moveThreads(ordnerId, threadIds, nachOrdnerId), texts.get(R.string.moved_to, name))
        }
    }

    fun schlummern(
        threadIds: List<String>,
        bis: Long,
    ) = umziehenMit(threadIds) { kern, ordnerId ->
        val jetzt = ZonedDateTime.now()
        val wann = wannLesbar(texts, Instant.ofEpochMilli(bis).atZone(jetzt.zone), jetzt)
        snoozeReceipt(texts, kern.snooze(ordnerId, threadIds, bis), wann)
    }

    /** „Rückgängig" in der Leiste: der Kern schiebt zurück, die Liste liest neu. */
    fun rueckgaengig(quittung: Quittung) {
        val verschiebung = quittung.verschiebung ?: return
        zustandFluss.update { it.copy(quittung = null) }
        bereich.launch {
            versuchen {
                quelle.kern().undoMove(verschiebung)
                neuLesen()
            }
        }
    }

    fun quittungGezeigt() = zustandFluss.update { it.copy(quittung = null) }

    /** Entwürfe aus der Liste verwerfen. Der Schlüssel der Zeile öffnet erst den Entwurf. */
    fun entwuerfeVerwerfen(schluessel: List<String>) {
        val ordnerId = zustandFluss.value.ordnerId ?: return
        val accountId = zustandFluss.value.kontoId
        zustandFluss.takeOut(ordnerId, schluessel)
        bereich.launch {
            versuchen {
                val kern = quelle.kern()
                schluessel.forEach { kern.discardDraft(kern.openDraft(ordnerId, it).id) }
                val text =
                    if (schluessel.size == 1) {
                        texts.get(R.string.draft_discarded)
                    } else {
                        texts.plural(R.plurals.drafts_discarded, schluessel.size, schluessel.size)
                    }
                zustandFluss.update { it.copy(meldung = text) }
            }
            zustandFluss.left(ordnerId, schluessel)
            versuchen { neuLesen() }
            if (accountId != null) draftsToServer(accountId)
        }
    }

    /** The question says "gone, on the server too": not only with the next sync (#12070). */
    private suspend fun draftsToServer(accountId: String) {
        try {
            quelle.kern().syncDrafts(accountId)
        } catch (_: CoreException) {
            // Offline: The next sync takes it along.
        }
    }

    /** Die Zeilen gehen sofort, der Kern erledigt den Rest; danach wird neu gelesen. */
    private fun umziehenMit(
        threadIds: List<String>,
        umzug: suspend (CoreInterface, String) -> Quittung,
    ) {
        val ordnerId = zustandFluss.value.ordnerId ?: return
        if (threadIds.isEmpty()) return
        zustandFluss.takeOut(ordnerId, threadIds)
        bereich.launch {
            versuchen {
                val kern = quelle.kern()
                val quittung = umzug(kern, ordnerId)
                zustandFluss.update { it.copy(quittung = quittung) }
            }
            zustandFluss.left(ordnerId, threadIds)
            versuchen {
                neuLesen()
            }
        }
    }

    private suspend fun versuchen(arbeit: suspend () -> Unit) {
        try {
            arbeit()
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
        }
    }
}

/** The rows go at once; until [left] nothing the store says brings them back. */
private fun MutableStateFlow<PostfachZustand>.takeOut(
    folderId: String,
    threadIds: List<String>,
) = update { now ->
    now.copy(
        zeilen = now.zeilen.filter { it.threadId !in threadIds },
        auswahl = now.auswahl - threadIds.toSet(),
        leaving = now.leaving + threadIds.map { folderId to it },
    )
}

/** The core has answered: From here on the store says what is in the folder, also what had to stay. */
private fun MutableStateFlow<PostfachZustand>.left(
    folderId: String,
    threadIds: List<String>,
) = update { now -> now.copy(leaving = now.leaving - threadIds.map { folderId to it }.toSet()) }
