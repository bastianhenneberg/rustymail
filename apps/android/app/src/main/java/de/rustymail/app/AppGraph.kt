package de.rustymail.app

import android.content.Context
import de.rustymail.app.kern.Darstellung
import de.rustymail.app.kern.DateiTresor
import de.rustymail.app.kern.Ereignisse
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.KeystoreVersiegler
import de.rustymail.app.kern.Quittungen
import de.rustymail.app.kern.RustKern
import de.rustymail.app.kern.Wache
import de.rustymail.kern.Fehler
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File

/**
 * Woraus die Bildschirme gebaut werden: der Kern samt Tresor und Ereignissen,
 * die Wache über die Konten und ein Bereich für Arbeit, die einen Bildschirm
 * überlebt (das letzte Speichern eines Entwurfs).
 */
class AppGraph(
    kontext: Context,
    io: CoroutineDispatcher = Dispatchers.IO,
) {
    val ereignisse = Ereignisse()

    /** Mail und Zugangsdaten beide ohne Sicherung: siehe Manifest. */
    val kern: KernQuelle =
        RustKern(
            datenverzeichnis = File(kontext.noBackupFilesDir, "postfach"),
            tresor = DateiTresor(File(kontext.noBackupFilesDir, "tresor"), KeystoreVersiegler()),
            hoerer = ereignisse,
            io = io,
        )

    /** Hell, dunkel, System — wie auf dem Desktop eine eigene Datei. */
    val darstellung = Darstellung(File(kontext.filesDir, "darstellung"))

    /** Rückgängig für Bildschirme, die nach dem Umzug zugehen. */
    val quittungen = Quittungen()

    val bereich = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val wache = Wache(kern, bereich)

    /**
     * Trägt Bestand von vor dem Suchindex nach, stapelweise bis nichts mehr
     * fehlt. Jeder Stapel ist für sich gesichert; ein Abbruch kostet nichts.
     */
    fun sucheNachtragen() {
        bereich.launch {
            try {
                val kern = kern.kern()
                do {
                    val nachgetragen = kern.sucheNachtragen(STAPEL)
                } while (nachgetragen > 0u)
            } catch (_: Fehler) {
                // Beim nächsten Start weiter.
            }
        }
    }

    private companion object {
        const val STAPEL = 200u
    }
}
