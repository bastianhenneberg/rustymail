package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.CoreException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** An attachment ready for another app: open it ([share] false) or send it on. */
data class Handover(
    val file: File,
    val mediaType: String,
    val share: Boolean,
)

/**
 * Opens and shares attachments. Another app can only read a file, so the
 * attachment goes into [folder] (in the app's cache, handed over by a
 * FileProvider, never readable by anyone without the grant). Only the last
 * one stays: each new one clears the folder, and so does the next start.
 */
class AttachmentViewModel(
    private val quelle: KernQuelle,
    private val folder: File,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val texts: Texts,
) : ViewModel() {
    private val handovers = Channel<Handover>(Channel.BUFFERED)

    /** Each once: the screen starts the other app. */
    val handover: Flow<Handover> = handovers.receiveAsFlow()

    private val messageFlow = MutableStateFlow<String?>(null)
    val message: StateFlow<String?> = messageFlow.asStateFlow()

    private val busyFlow = MutableStateFlow<String?>(null)

    /** The attachment being fetched, for a quiet progress mark. */
    val busy: StateFlow<String?> = busyFlow.asStateFlow()

    init {
        viewModelScope.launch { withContext(io) { clear() } }
    }

    fun open(anhang: AttachmentInfo) = handOver(anhang, share = false)

    fun share(anhang: AttachmentInfo) = handOver(anhang, share = true)

    /** No app for this kind of file: say so, and point to sharing. */
    fun noApp(name: String) {
        messageFlow.value = texts.get(R.string.no_app_opens_file, name)
    }

    fun messageShown() {
        messageFlow.value = null
    }

    private fun handOver(
        anhang: AttachmentInfo,
        share: Boolean,
    ) {
        if (busyFlow.value != null) return
        busyFlow.value = anhang.id
        viewModelScope.launch {
            try {
                val inhalt = quelle.kern().attachment(anhang.id)
                val file =
                    withContext(io) {
                        clear()
                        // A folder per handover: two attachments of the same name never meet.
                        val own = File(folder, System.nanoTime().toString()).apply { mkdirs() }
                        File(own, safeName(inhalt.fileName, texts.get(R.string.attachment)))
                            .apply { writeBytes(inhalt.content) }
                    }
                handovers.send(Handover(file, mediaType(inhalt.mediaType), share))
            } catch (fehler: CoreException) {
                messageFlow.value = texts.coreError(fehler)
            } catch (_: IOException) {
                messageFlow.value = texts.get(R.string.attachment_not_stored)
            } finally {
                busyFlow.value = null
            }
        }
    }

    private fun clear() {
        folder.deleteRecursively()
        folder.mkdirs()
    }
}

/**
 * The file name from the mail, as a name in one folder: the sender chooses it,
 * so no path parts, no hidden file, nothing a file system refuses. Nothing
 * left: [fallback], „Anhang“ in the app's language.
 */
internal fun safeName(
    name: String,
    fallback: String,
): String {
    val last = name.substringAfterLast('/').substringAfterLast('\\')
    val clean =
        last
            .filterNot { it.isISOControl() || it in "<>:\"|?*" }
            .trim()
            .trimStart('.')
            .take(MAX_NAME)
    return clean.ifBlank { fallback }
}

/** `text/plain; charset=utf-8` → `text/plain`; unknown → bytes. */
internal fun mediaType(type: String): String =
    type
        .substringBefore(';')
        .trim()
        .lowercase()
        .takeIf { '/' in it } ?: "application/octet-stream"

private const val MAX_NAME = 120
