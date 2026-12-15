package de.rustymail.app.navigation

import android.Manifest
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.ManagedActivityResultLauncher
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleResumeEffect
import de.rustymail.app.AppGraph

/**
 * Die Erlaubnis für Benachrichtigungen. Ab Android 13 fragt die App einmal
 * von sich aus (wenn das Postfach zum ersten Mal steht) und sonst nur, wenn
 * jemand die Benachrichtigungen in den Einstellungen einschaltet. Hat Android
 * sie abgelehnt, führt „Erlauben“ in die Einstellungen des Systems.
 */
class Erlaubnis internal constructor(
    private val kontext: Context,
    private val graph: AppGraph,
    private val starter: ManagedActivityResultLauncher<String, Boolean>,
    private val stand: State<Boolean>,
) {
    /** Darf die App melden? Neu gelesen bei jedem Wiederkommen und nach der Antwort. */
    val erteilt: Boolean get() = stand.value

    /** Fragt Android, wo das nötig und möglich ist. */
    fun fragen() {
        if (erteilt || Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        graph.benachrichtigungen.gefragtMerken()
        starter.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    /** Einmal je Installation, und nur, wenn die Benachrichtigungen an sind. */
    fun einmalFragen() {
        if (!graph.benachrichtigungen.gefragt && graph.benachrichtigungen.an.value) fragen()
    }

    fun systemEinstellungen() {
        kontext.startActivity(
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, kontext.packageName)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/** Die Erlaubnis für diesen Bildschirm; sie ändert sich auch in den Einstellungen des Systems. */
@Composable
fun rememberErlaubnis(graph: AppGraph): Erlaubnis {
    val kontext = LocalContext.current
    val stand = remember { mutableStateOf(graph.postmelder.darfMelden) }
    val starter =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
            stand.value = graph.postmelder.darfMelden
        }
    LifecycleResumeEffect(Unit) {
        stand.value = graph.postmelder.darfMelden
        onPauseOrDispose {}
    }
    return remember(starter) { Erlaubnis(kontext, graph, starter, stand) }
}
