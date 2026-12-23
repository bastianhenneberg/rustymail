package de.rustymail.app.lesen

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.AttachmentContent
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.RemoteContentPermission
import de.rustymail.core.RemoteContentState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

/** Woher die Blätter eines Gesprächs ihre Bilder bekommen. */
interface Bilderquelle {
    /** Nachrichten, deren fremde Bilder laden dürfen: angetippt oder über den Absender freigegeben. */
    val erlaubt: StateFlow<Set<String>>

    /** Was der Kern je Nachricht über die Freigabe ihres Absenders sagt. */
    val stand: StateFlow<Map<String, RemoteContentState>>

    /** Die Bilder fremder Server in dieser einen Nachricht erlauben. */
    fun erlauben(nachrichtId: String)

    /** Die Bilder dieses Absenders künftig ohne Nachfrage laden — oder wieder fragen. */
    fun freigeben(
        absender: String,
        immer: Boolean,
    )

    /** Für die WebView einer Nachricht, auf ihrem Lade-Thread. */
    fun anfrage(
        nachrichtId: String,
        adresse: String,
    ): Abschottung.Antwort
}

/**
 * Die Bilder kommen über den Kern. Das Antippen gilt, solange das Gespräch
 * offen ist; die Freigabe eines Absenders merkt sich der Kern, und er
 * entscheidet auch, für welche Nachricht sie gilt.
 */
class Mailbilder(
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val texts: Texts,
    private val melden: (String) -> Unit,
) : Bilderquelle {
    private val erlaubtFluss = MutableStateFlow(emptySet<String>())
    override val erlaubt: StateFlow<Set<String>> = erlaubtFluss.asStateFlow()

    private val standFluss = MutableStateFlow(emptyMap<String, RemoteContentState>())
    override val stand: StateFlow<Map<String, RemoteContentState>> = standFluss.asStateFlow()

    override fun erlauben(nachrichtId: String) = erlaubtFluss.update { it + nachrichtId }

    /**
     * Den Kern nach diesen Nachrichten fragen — bevor sie erscheinen, sonst
     * lädt ein freigegebenes Blatt erst ohne und dann noch einmal mit Bildern.
     */
    suspend fun nachsehen(nachrichtIds: List<String>) {
        val neu =
            try {
                quelle.kern().remoteContentState(nachrichtIds).associateBy { it.localId }
            } catch (_: CoreException) {
                // Ohne Auskunft bleiben fremde Bilder gesperrt, bis jemand sie antippt.
                return
            }
        val vorher = sofort(standFluss.value)
        standFluss.value = neu
        erlaubtFluss.update { it - vorher + sofort(neu) }
    }

    override fun freigeben(
        absender: String,
        immer: Boolean,
    ) {
        bereich.launch {
            try {
                val kern = quelle.kern()
                if (immer) kern.setRemoteContent(absender) else kern.removeRemoteContent(absender)
                nachsehen(standFluss.value.keys.toList())
            } catch (fehler: CoreException) {
                melden(texts.coreError(fehler))
            }
        }
    }

    private fun sofort(stand: Map<String, RemoteContentState>) =
        stand.filterValues { it.permission == RemoteContentPermission.ALLOWED }.keys

    /**
     * Nie auf dem Hauptthread: blockiert, bis der Kern geantwortet hat. Ein
     * Fehler des Kerns heisst „gibt es nicht".
     */
    override fun anfrage(
        nachrichtId: String,
        adresse: String,
    ): Abschottung.Antwort =
        Abschottung.antworten(
            adresse,
            fremdeErlaubt = nachrichtId in erlaubtFluss.value,
            inline = { kennung -> holen { it.inlineImage(nachrichtId, kennung) } },
            fremd = { ziel -> holen { it.remoteImage(ziel) } },
        )

    private fun holen(weg: suspend (CoreInterface) -> AttachmentContent) =
        runBlocking {
            try {
                weg(quelle.kern()).let { Abschottung.Bild(it.mediaType, it.content) }
            } catch (_: CoreException) {
                null
            }
        }
}
