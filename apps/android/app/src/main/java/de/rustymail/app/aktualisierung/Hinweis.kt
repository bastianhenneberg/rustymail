package de.rustymail.app.aktualisierung

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.dp

/**
 * Nennt die neuere [fassung] und öffnet ihr APK im Browser. Laden und
 * Installieren übernimmt das System; die App hat dafür keine Rechte.
 */
@Composable
fun Aktualisierungshinweis(fassung: Fassung) {
    val oeffner = LocalUriHandler.current
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Neue Version $fassung",
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = { oeffner.openUri(fassung.apk) }) { Text("Herunterladen") }
    }
}
