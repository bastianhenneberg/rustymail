package de.rustymail.app.kern

import java.io.File
import java.io.IOException

/**
 * Eine Einstellung des Geräts als ein Wort in einer eigenen Datei, wie auf dem
 * Desktop: Sie gehört nicht zum Konto und braucht weder Kern noch Wanderung.
 */
internal class Wortdatei(
    private val datei: File,
) {
    /** Ohne Datei, oder wenn sie nicht zu lesen ist: nichts. */
    fun lesen(): String? =
        try {
            datei.takeIf { it.isFile }?.readText()?.trim()
        } catch (_: IOException) {
            null
        }

    /** Über eine Zwischendatei: Ein Abbruch mitten im Schreiben lässt die alte stehen. */
    fun schreiben(wort: String) {
        try {
            datei.parentFile?.mkdirs()
            val zwischen = File(datei.path + ".neu") // i18n: keep — file name
            zwischen.writeText(wort)
            if (!zwischen.renameTo(datei)) zwischen.delete()
        } catch (_: IOException) {
            // Gilt dann bis zum nächsten Start; die Wahl ist nicht verloren, nur nicht gemerkt.
        }
    }
}
