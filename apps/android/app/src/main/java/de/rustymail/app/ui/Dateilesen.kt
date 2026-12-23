package de.rustymail.app.ui

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import de.rustymail.kern.Datei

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
): Datei? = dateiLesen(kontext, uri, ATTACHMENT_LIMIT)

private const val ATTACHMENT_LIMIT = 25 * 1024 * 1024

/** Eine gewählte Datei: Name, Typ, Inhalt — oder `null`, wenn sie nicht lesbar ist. */
internal fun dateiLesen(
    kontext: Context,
    uri: Uri,
    grenze: Int = LESEGRENZE,
): Datei? {
    val aufloeser = kontext.contentResolver
    val name =
        aufloeser.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { zeiger ->
            if (zeiger.moveToFirst()) zeiger.getString(0) else null
        } ?: "datei"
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
    return Datei(dateiname = name, medientyp = aufloeser.getType(uri), inhalt = inhalt)
}

/**
 * Ein Bild aus der Fotoauswahl. Deren Anzeigename ist eine Nummer („19“), und
 * aus dem Dateinamen macht der Kern den Alt-Text — der beim Antworten im Zitat
 * steht. Deshalb heisst es „Foto“ wie auf iOS; die Endung folgt dem Typ.
 */
internal fun fotoLesen(
    kontext: Context,
    uri: Uri,
): Datei? =
    dateiLesen(kontext, uri)?.let { datei ->
        val endung =
            when (datei.medientyp) {
                "image/jpeg" -> "jpg"
                "image/png" -> "png"
                "image/gif" -> "gif"
                else -> datei.dateiname.substringAfterLast('.', "")
            }
        datei.copy(dateiname = if (endung.isEmpty()) "Foto" else "Foto.$endung")
    }

private const val STUECK = 64 * 1024
