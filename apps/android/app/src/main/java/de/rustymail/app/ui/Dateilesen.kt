package de.rustymail.app.ui

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import de.rustymail.app.R
import de.rustymail.core.DraftFile

/**
 * Grösser liest niemand ein. Etwas über der grössten Grenze des Kerns (ein
 * Bild im Text: 10 MB), damit er das Zuviel mit Begründung ablehnt, statt
 * ein abgeschnittenes Bild zu sehen.
 */
private const val LESEGRENZE = 11 * 1024 * 1024

/**
 * A file to attach: read up to just over the core's limit for all attachments
 * of a mail (25 MB), so that the core refuses too much with its reason instead
 * of sending a cut-off file. Blocks: on IO.
 */
internal fun attachmentRead(
    kontext: Context,
    uri: Uri,
): DraftFile? = dateiLesen(kontext, uri, ATTACHMENT_LIMIT)

private const val ATTACHMENT_LIMIT = 25 * 1024 * 1024

/** Eine gewählte Datei: Name, Typ, Inhalt — oder `null`, wenn sie nicht lesbar ist. */
internal fun dateiLesen(
    kontext: Context,
    uri: Uri,
    grenze: Int = LESEGRENZE,
): DraftFile? {
    val aufloeser = kontext.contentResolver
    val name =
        aufloeser.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { zeiger ->
            if (zeiger.moveToFirst()) zeiger.getString(0) else null
        } ?: kontext.getString(R.string.file_fallback_name)
    val inhalt =
        aufloeser.openInputStream(uri)?.use { strom ->
            val puffer = java.io.ByteArrayOutputStream()
            val stueck = ByteArray(STUECK)
            while (puffer.size() <= grenze) {
                val gelesen = strom.read(stueck)
                if (gelesen < 0) break
                puffer.write(stueck, 0, gelesen)
            }
            // Was darüber ist, bleibt ungelesen: Zu gross ist es so oder so, und
            // das sagt der Kern mit der Grenze dazu.
            puffer.toByteArray()
        } ?: return null
    return DraftFile(fileName = name, mediaType = aufloeser.getType(uri), content = inhalt)
}

/**
 * Ein Bild aus der Fotoauswahl. Deren Anzeigename ist eine Nummer („19“), und
 * aus dem Dateinamen macht der Kern den Alt-Text — der beim Antworten im Zitat
 * steht. Deshalb heisst es „Foto“ wie auf iOS; die Endung folgt dem Typ.
 */
internal fun fotoLesen(
    kontext: Context,
    uri: Uri,
): DraftFile? =
    dateiLesen(kontext, uri)?.let { datei ->
        val endung =
            when (datei.mediaType) {
                "image/jpeg" -> "jpg"
                "image/png" -> "png"
                "image/gif" -> "gif"
                else -> datei.fileName.substringAfterLast('.', "")
            }
        val foto = kontext.getString(R.string.photo_file_name)
        datei.copy(fileName = if (endung.isEmpty()) foto else "$foto.$endung")
    }

private const val STUECK = 64 * 1024
