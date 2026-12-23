package de.rustymail.app.kern

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import de.rustymail.app.R

/**
 * Hält die App wach, solange die Anmeldeseite im Browser offen ist.
 *
 * Hinter dem Browser liegt die App im Hintergrund. Android friert sie dort
 * nach gut einer Minute ein und nimmt ihr das Netz (im Emulator, API 36,
 * gemessen: `freezing …` nach ~70 s, `blocked=APP_BACKGROUND`). Dann hört
 * der Lauscher die Rückkehr nicht, und der Browser hängt, bis jemand von Hand
 * in die App wechselt — wer Passwort und zweiten Faktor eintippt, braucht
 * oft länger. Ein Vordergrunddienst hält Prozess und Netz offen.
 *
 * Ab Android 14 als `shortService`: ohne eigene Berechtigung, höchstens drei
 * Minuten. Läuft die Zeit ab, endet er; die Anmeldung geht dann weiter, sobald
 * die App wieder vorn ist.
 */
class AnmeldeDienst : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(
        intent: Intent?,
        flags: Int,
        startId: Int,
    ): Int {
        val verwalter = getSystemService(NotificationManager::class.java)
        verwalter.createNotificationChannel(
            NotificationChannel(KANAL, getString(R.string.login), NotificationManager.IMPORTANCE_LOW).apply {
                description = getString(R.string.login_channel_description)
            },
        )
        val meldung =
            Notification
                .Builder(this, KANAL)
                .setSmallIcon(R.drawable.ic_neue_post)
                .setContentTitle(getString(R.string.browser_login_running))
                .setContentText(getString(R.string.browser_login_continues_in_app))
                .setOngoing(true)
                .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(KENNUNG, meldung, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
        } else {
            startForeground(KENNUNG, meldung)
        }
        return START_NOT_STICKY
    }

    /** Die drei Minuten eines `shortService` sind um: sofort enden, sonst gilt die App als hängend. */
    override fun onTimeout(startId: Int) {
        stopSelf()
    }

    companion object {
        private const val KANAL = "anmeldung"
        private const val KENNUNG = 2

        /**
         * Wach halten; der Rückgabewert gibt wieder frei. Verweigert das
         * System den Dienst (die App ist schon nicht mehr vorn), läuft die
         * Anmeldung ohne ihn weiter — sie dauert dann nur womöglich, bis die
         * App wieder vorn ist.
         */
        fun wachHalten(kontext: Context): () -> Unit {
            val absicht = Intent(kontext, AnmeldeDienst::class.java)
            try {
                kontext.startForegroundService(absicht)
            } catch (_: IllegalStateException) {
                return {}
            }
            return { kontext.stopService(absicht) }
        }
    }
}
