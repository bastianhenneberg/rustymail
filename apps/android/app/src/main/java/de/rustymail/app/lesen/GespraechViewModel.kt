package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.Ziel
import de.rustymail.app.kern.quittung
import de.rustymail.app.kern.snoozeReceipt
import de.rustymail.app.kern.umziehen
import de.rustymail.app.postfach.FilingPlace
import de.rustymail.app.postfach.benannteOrdner
import de.rustymail.app.postfach.filingPlaces
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.wannLesbar
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Event
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.MessageInfo
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZonedDateTime

data class GespraechZustand(
    val nachrichten: List<MessageInfo> = emptyList(),
    val laedt: Boolean = true,
    val markiert: Boolean = false,
    val meldung: String? = null,
    /** Archiviert oder gelöscht: Die Oberfläche geht zurück. */
    val weg: Boolean = false,
    /** Wohin es verschoben werden kann. */
    val filingPlaces: List<FilingPlace> = emptyList(),
    /** Where „Als Spam“ moves to; `null` without such a folder and when the conversation is in it. */
    val spamFolder: FolderInfo? = null,
    /** Was davon offen steht. */
    val stapel: Stapel = Stapel.anfangs(nachrichten),
    /** Die gekürzten Fassungen, je Nachricht ([Fassungen]). */
    val fassungen: Map<String, Fassungen> = emptyMap(),
)

/** Welches Gespräch, und ob es beim Öffnen markiert war. */
data class Gespraechsort(
    val ordnerId: String,
    val threadId: String,
    val markiert: Boolean = false,
) {
    val kontoId: String get() = ordnerId.substringBefore('/')
}

/**
 * Ein Gespräch, älteste Nachricht zuerst. Beim Öffnen gilt es als gelesen —
 * erst nachdem es da ist, nicht schon beim Antippen: Scheitert das Laden,
 * bleibt es ungelesen.
 *
 * Solange es offen ist, zieht es nach: Was ein Abgleich bringt, kommt
 * zugeklappt dazu, vor allem die eigenen Antworten aus „Gesendet“.
 */
@Suppress("LongParameterList") // Tests replace what needs the core's native library.
class GespraechViewModel(
    private val quelle: KernQuelle,
    private val ort: Gespraechsort,
    ereignisse: Flow<Event> = emptyFlow(),
    /** Das Rückgängig zeigt das Postfach: Dieser Bildschirm geht nach dem Umzug zu. */
    private val melden: (Quittung) -> Unit = {},
    falter: Falter = KernFalter(),
    private val texts: Texts,
    /** The core's `folderForRole`; tests run without the core. */
    private val folderForRole: (List<FolderInfo>, FolderRole) -> FolderInfo? = { _, _ -> null },
) : ViewModel() {
    private val ordnerId = ort.ordnerId
    private val threadId = ort.threadId
    private val zustandFluss = MutableStateFlow(GespraechZustand(markiert = ort.markiert))
    val zustand: StateFlow<GespraechZustand> = zustandFluss.asStateFlow()

    val bilder = Mailbilder(quelle, viewModelScope, texts) { text -> zustandFluss.update { it.copy(meldung = text) } }

    /** Laden, nachziehen, auf- und zuklappen. */
    val lesestand =
        Lesestand(zustandFluss, quelle, ort, falter, bilder) { arbeit -> viewModelScope.launch { versuchen(arbeit) } }

    init {
        // Zuerst zuhören: Was während des Ladens kommt, zieht danach nach.
        viewModelScope.launch { lesestand.zuhoeren(ereignisse) }
        viewModelScope.launch {
            versuchen { lesestand.laden() }
            try {
                readFolders()
            } catch (_: CoreException) {
                // The menu offers less; „Verschieben“ asks again and says why.
            }
        }
    }

    fun markieren() {
        val neu = !zustandFluss.value.markiert
        viewModelScope.launch {
            versuchen {
                quelle.kern().setFlagged(ordnerId, threadId, neu)
                zustandFluss.update { it.copy(markiert = neu) }
            }
        }
    }

    fun ungelesen() {
        viewModelScope.launch {
            versuchen {
                quelle.kern().setSeen(ordnerId, threadId, false)
                zustandFluss.update { it.copy(weg = true) }
            }
        }
    }

    fun archivieren() = umziehen { it.umziehen(texts, ordnerId, listOf(threadId), Ziel.ARCHIV) }

    fun loeschen() = umziehen { it.umziehen(texts, ordnerId, listOf(threadId), Ziel.PAPIERKORB) }

    fun schlummern(bis: Long) =
        umziehen { kern ->
            val jetzt = ZonedDateTime.now()
            val wann = wannLesbar(texts, Instant.ofEpochMilli(bis).atZone(jetzt.zone), jetzt)
            snoozeReceipt(texts, kern.snooze(ordnerId, listOf(threadId), bis), wann)
        }

    /** Die Ordner für „Verschieben nach", mit den Namen wie in der Schublade. */
    fun ordnerHolen() {
        viewModelScope.launch { versuchen { readFolders() } }
    }

    private suspend fun readFolders() {
        val folders = quelle.kern().benannteOrdner(ort.kontoId, texts::folderName)
        zustandFluss.update {
            it.copy(
                filingPlaces = filingPlaces(folders, from = ordnerId),
                spamFolder = folderForRole(folders, FolderRole.SPAM)?.takeIf { spam -> spam.id != ordnerId },
            )
        }
    }

    /** [known]: the folder's name where the folders were not fetched (a suggested folder). */
    fun verschieben(
        nachOrdnerId: String,
        known: String? = null,
    ) {
        val name =
            known ?: zustandFluss.value.filingPlaces
                .firstOrNull { it.folder.id == nachOrdnerId }
                ?.folder
                ?.label ?: texts.get(R.string.folder_elsewhere)
        umziehen {
            quittung(
                texts,
                it.moveThreads(ordnerId, listOf(threadId), nachOrdnerId),
                texts.get(R.string.moved_to, name),
            )
        }
    }

    private fun umziehen(umzug: suspend (CoreInterface) -> Quittung) {
        viewModelScope.launch {
            versuchen {
                melden(umzug(quelle.kern()))
                zustandFluss.update { it.copy(weg = true) }
            }
        }
    }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    private suspend fun versuchen(arbeit: suspend () -> Unit) {
        try {
            arbeit()
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(meldung = texts.coreError(fehler), laedt = false) }
        }
    }
}
