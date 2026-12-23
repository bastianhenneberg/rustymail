package de.rustymail.app.kern

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import de.rustymail.app.MainActivity
import de.rustymail.app.R

/**
 * Die Benachrichtigungen des Systems: ein Kanal „Neue Post“, je Konto eine
 * Benachrichtigung (die Kennung ist das Konto, eine neue ersetzt die alte).
 * Der Druck darauf öffnet die App über einen ausdrücklichen, unveränderlichen
 * Intent an die eigene Activity — nichts Fremdes kann ihn umlenken.
 */
class SystemAnzeige(
    private val kontext: Context,
) : Anzeige {
    private val verwalter = kontext.getSystemService(NotificationManager::class.java)

    init {
        verwalter.createNotificationChannel(
            NotificationChannel(
                KANAL,
                kontext.getString(R.string.new_mail),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply {
                description = kontext.getString(R.string.new_mail_channel_description)
            },
        )
    }

    override val erlaubt: Boolean
        get() =
            verwalter.areNotificationsEnabled() &&
                (
                    Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                        kontext.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
                        PackageManager.PERMISSION_GRANTED
                )

    override fun zeigen(
        gemeldet: Gemeldet,
        ueberschrift: String,
        text: String,
    ) {
        if (!erlaubt) return
        val oeffnen =
            PendingIntent.getActivity(
                kontext,
                gemeldet.kontoId.hashCode(),
                gemeldet.ziel.alsIntent(kontext),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        val meldung =
            Notification
                .Builder(kontext, KANAL)
                .setSmallIcon(R.drawable.ic_neue_post)
                .setContentTitle(ueberschrift)
                .setContentText(text.substringBefore('\n'))
                .setStyle(Notification.BigTextStyle().bigText(text))
                .setNumber(gemeldet.nachrichten.size)
                .setCategory(Notification.CATEGORY_EMAIL)
                .setWhen(gemeldet.nachrichten.maxOf { it.sentAt })
                .setShowWhen(true)
                .setContentIntent(oeffnen)
                .setAutoCancel(true)
                .build()
        verwalter.notify(gemeldet.kontoId, KENNUNG, meldung)
    }

    override fun wegnehmen() = verwalter.cancelAll()

    private companion object {
        const val KANAL = "neue-post"
        const val KENNUNG = 1
    }
}

private const val KONTO = "de.rustymail.app.postziel.konto"
private const val ORDNER = "de.rustymail.app.postziel.ordner"
private const val THREAD = "de.rustymail.app.postziel.thread"
private const val BETREFF = "de.rustymail.app.postziel.betreff"

/** Holt die App nach vorn, ohne eine zweite Activity über die erste zu legen. */
fun Postziel.alsIntent(kontext: Context): Intent =
    Intent(kontext, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        .putExtra(KONTO, kontoId)
        .putExtra(ORDNER, ordnerId)
        .putExtra(THREAD, threadId)
        .putExtra(BETREFF, betreff)

/** Das Ziel aus einem Intent der eigenen Benachrichtigung, sonst `null`. */
fun Intent.postziel(): Postziel? {
    val kontoId = getStringExtra(KONTO)
    val ordnerId = getStringExtra(ORDNER)
    return if (kontoId != null && ordnerId != null) {
        Postziel(kontoId, ordnerId, getStringExtra(THREAD), getStringExtra(BETREFF).orEmpty())
    } else {
        null
    }
}
