package de.rustymail.app.aktualisierung

import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.os.Build
import de.rustymail.app.RustyMailApplication
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/**
 * Gibt ein APK in einer Session an Androids Installer und wartet, bis jemand
 * die Frage des Systems beantwortet hat. Die Frage erscheint erst, wenn die
 * App vorn ist: Von hinten darf sie keinen Bildschirm öffnen.
 */
class Uebergabe(
    private val kontext: Context,
    private val io: CoroutineDispatcher,
    private val vorn: suspend () -> Unit,
) {
    private val installer = kontext.packageManager.packageInstaller
    private val antworten = MutableSharedFlow<Intent>(extraBufferCapacity = 8)

    /** Ob die App überhaupt etwas installieren darf; der Nutzer erlaubt es in den Einstellungen. */
    fun erlaubt(): Boolean = kontext.packageManager.canRequestPackageInstalls()

    /** Was [Installationsmelder] von Android bekommt. */
    fun antwort(absicht: Intent) {
        antworten.tryEmit(absicht)
    }

    /**
     * Verbraucht [apk]. Kehrt zurück, wenn die Frage verneint wurde. Nach einem Ja beendet
     * Android die App. Alles andere ist ein [Aktualisierungsfehler].
     */
    suspend fun uebergeben(apk: File) {
        val nummer = withContext(io) { anlegen(apk) }
        try {
            val ende =
                antworten
                    .onSubscription { abschicken(nummer) }
                    .filter { it.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) == nummer }
                    .first { !rueckfrage(it) }
            installationsfehler(ende.status())?.let { throw Aktualisierungsfehler(it) }
        } finally {
            verwerfen(nummer)
        }
    }

    private fun anlegen(apk: File): Int {
        // Reste eines Laufs, den Android samt der App beendet hat.
        installer.mySessions.forEach { verwerfen(it.sessionId) }
        val auftrag =
            SessionParams(SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(kontext.packageName)
                setSize(apk.length())
            }
        var nummer: Int? = null
        try {
            nummer = installer.createSession(auftrag)
            installer.openSession(nummer).use { session ->
                session.openWrite("rustymail", 0, apk.length()).use { senke ->
                    apk.inputStream().use { it.copyTo(senke) }
                    session.fsync(senke)
                }
            }
            // Android hat jetzt seine eigene Kopie. Nach einem Ja räumt hier niemand
            // mehr auf: Die App endet mitten in der Installation.
            apk.delete()
            return nummer
        } catch (fehler: IOException) {
            nummer?.let(::verwerfen)
            throw Aktualisierungsfehler("Android nimmt die neue Version nicht an. Ist genug Speicher frei?", fehler)
        }
    }

    private suspend fun abschicken(nummer: Int) {
        // Änderbar, weil Android das Ergebnis hineinschreibt; das Ziel steht fest.
        val aenderbar = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val melder =
            PendingIntent.getBroadcast(
                kontext,
                nummer,
                Intent(kontext, Installationsmelder::class.java),
                PendingIntent.FLAG_UPDATE_CURRENT or aenderbar,
            )
        withContext(io) { installer.openSession(nummer).use { it.commit(melder.intentSender) } }
    }

    /** Öffnet die Frage des Systems, falls [antwort] eine ist. */
    private suspend fun rueckfrage(antwort: Intent): Boolean {
        if (antwort.status() != PackageInstaller.STATUS_PENDING_USER_ACTION) return false
        vorn()
        try {
            kontext.startActivity(checkNotNull(antwort.frage()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (fehler: ActivityNotFoundException) {
            throw Aktualisierungsfehler("Auf diesem Gerät lassen sich keine Apps installieren.", fehler)
        }
        return true
    }

    private fun verwerfen(nummer: Int) {
        try {
            installer.abandonSession(nummer)
        } catch (_: SecurityException) {
            // Schon abgeschlossen: Dann gibt es sie nicht mehr.
        }
    }
}

private fun Intent.status() = getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)

private fun Intent.frage(): Intent? =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
    } else {
        @Suppress("DEPRECATION") // Der Ersatz kam erst mit Android 13.
        getParcelableExtra(Intent.EXTRA_INTENT)
    }

/** Die Meldung zum Ergebnis von Android; `null` nach Ja und nach Nein. */
fun installationsfehler(status: Int): String? =
    when (status) {
        PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> null
        PackageInstaller.STATUS_FAILURE_STORAGE -> "Für die neue Version ist zu wenig Speicher frei."
        PackageInstaller.STATUS_FAILURE_BLOCKED -> "Dieses Gerät hat die Installation blockiert."
        else -> "Android hat die neue Version abgelehnt."
    }

/** Nimmt Androids Antworten zur Session entgegen. Nicht exportiert: Nur das System ruft ihn. */
class Installationsmelder : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        (context.applicationContext as RustyMailApplication).graph.uebergabe.antwort(intent)
    }
}
