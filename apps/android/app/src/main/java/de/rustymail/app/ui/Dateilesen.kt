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

/** Eine gewählte Datei: Name, Typ, Inhalt — oder `null`, wenn sie nicht lesbar ist. */
internal fun dateiLesen(
    kontext: Context,
    uri: Uri,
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
            while (puffer.size() <= LESEGRENZE) {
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

private const val STUECK = 64 * 1024
