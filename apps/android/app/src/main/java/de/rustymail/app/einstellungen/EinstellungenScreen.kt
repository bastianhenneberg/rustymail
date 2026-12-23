package de.rustymail.app.einstellungen

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.MailFont
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.ReadingOrder

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EinstellungenScreen(
    kernstand: Kernstand,
    aussehen: Aussehen,
    meldestand: Meldestand,
    version: String,
    aktionen: EinstellungenAktionen,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Einstellungen") },
                navigationIcon = {
                    IconButton(onClick = aktionen::zurueck) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Zurück")
                    }
                },
            )
        },
    ) { innen ->
        Column(Modifier.padding(innen).fillMaxSize().verticalScroll(rememberScrollState())) {
            Ueberschrift("Konten")
            kernstand.konten.forEach { konto ->
                ListItem(
                    headlineContent = { Text(konto.beschriftung) },
                    supportingContent = { if (konto.adresse != konto.beschriftung) Text(konto.adresse) },
                    trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
                    modifier = Modifier.selectable(selected = false, role = Role.Button) { aktionen.konto(konto.id) },
                )
            }
            ListItem(
                headlineContent = { Text("Konto hinzufügen") },
                leadingContent = { Icon(Icons.Filled.Add, contentDescription = null) },
                modifier =
                    Modifier
                        .selectable(selected = false, role = Role.Button, onClick = aktionen::kontoHinzufuegen),
            )
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            ListItem(
                headlineContent = { Text("Assistent") },
                supportingContent = { Text("Gespräche zusammenfassen mit Claude oder Ollama") },
                trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
                modifier = Modifier.selectable(selected = false, role = Role.Button, onClick = aktionen::assistant),
            )
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Aussehenwahl(aussehen, aktionen)
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Benachrichtigungen(meldestand, aktionen)
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Bilderfreigaben(kernstand.bilderfreigaben, aktionen::bilderfreigabeEntfernen)
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Ueberschrift("Über RustyMail")
            ListItem(headlineContent = { Text("Version") }, supportingContent = { Text(version) })
        }
    }
}

/** How the app looks and reads: light/dark, colours, the order in a conversation. Each choice applies at once. */
@Composable
private fun Aussehenwahl(
    aussehen: Aussehen,
    aktionen: EinstellungenAktionen,
) {
    Ueberschrift("Darstellung")
    Auswahl(
        listOf(Modus.SYSTEM to "Wie das System", Modus.HELL to "Hell", Modus.DUNKEL to "Dunkel"),
        aussehen.modus,
        aktionen::darstellung,
    )
    Ueberschrift("Farbschema")
    Auswahl(
        listOf(Farbschema.STANDARD to "Standard", Farbschema.BIENENSTOCK to "Bienenstock"),
        aussehen.farbschema,
        aktionen::farbschema,
    )
    HorizontalDivider(Modifier.padding(vertical = 8.dp))
    Ueberschrift("Gespräche")
    Auswahl(
        listOf(
            ReadingOrder.OLDEST_FIRST to "Älteste Nachricht oben",
            ReadingOrder.NEWEST_FIRST to "Neueste Nachricht oben",
        ),
        aussehen.readingOrder,
        aktionen::readingOrder,
    )
    Ueberschrift("Schrift in Mails")
    Text(
        "Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos.",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
    Auswahl(
        listOf(MailFont.SANS_SERIF to "Serifenlos", MailFont.SERIF to "Mit Serifen"),
        aussehen.mailFont,
        aktionen::mailFont,
    )
}

/** Eines von mehreren; die Wahl gilt sofort. */
@Composable
private fun <T> Auswahl(
    moeglich: List<Pair<T, String>>,
    gewaehlt: T,
    waehlen: (T) -> Unit,
) {
    Column(Modifier.selectableGroup()) {
        for ((wahl, name) in moeglich) {
            ListItem(
                headlineContent = { Text(name) },
                leadingContent = { RadioButton(selected = gewaehlt == wahl, onClick = null) },
                modifier =
                    Modifier.selectable(selected = gewaehlt == wahl, role = Role.RadioButton) {
                        waehlen(wahl)
                    },
            )
        }
    }
}

@Composable
private fun Benachrichtigungen(
    meldestand: Meldestand,
    aktionen: EinstellungenAktionen,
) {
    Ueberschrift("Benachrichtigungen")
    ListItem(
        headlineContent = { Text("Bei neuer Post") },
        supportingContent = {
            Text("Wenn die App nicht vorn ist: Absender und Betreff neuer Mails im Eingang.")
        },
        trailingContent = { Switch(checked = meldestand.an, onCheckedChange = null) },
        modifier =
            Modifier.toggleable(value = meldestand.an, role = Role.Switch) {
                aktionen.benachrichtigungen(it)
            },
    )
    if (meldestand.an && !meldestand.erlaubt) {
        ListItem(
            headlineContent = { Text("Android erlaubt RustyMail keine Benachrichtigungen.") },
            trailingContent = { TextButton(onClick = aktionen::erlauben) { Text("Erlauben") } },
        )
    }
}

@Composable
private fun Bilderfreigaben(
    absender: List<String>,
    entfernen: (String) -> Unit,
) {
    Ueberschrift("Bilder automatisch laden")
    absender.forEach { adresse ->
        ListItem(
            headlineContent = { Text(adresse) },
            trailingContent = {
                IconButton(onClick = { entfernen(adresse) }) {
                    Icon(Icons.Filled.Delete, contentDescription = "$adresse entfernen")
                }
            },
        )
    }
    Text(
        if (absender.isEmpty()) {
            "Noch kein Absender. In einer Mail mit gesperrten Bildern: „Immer von … laden“."
        } else {
            "Diese Absender erfahren, wann du ihre Mails öffnest."
        },
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    )
}

@Composable
private fun Ueberschrift(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 16.dp, top = 16.dp, bottom = 4.dp),
    )
}
