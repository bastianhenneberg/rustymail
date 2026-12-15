package de.rustymail.app.einstellungen

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import de.rustymail.app.kern.Modus
import de.rustymail.kern.KontoAnsicht

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EinstellungenScreen(
    konten: List<KontoAnsicht>,
    modus: Modus,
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
            konten.forEach { konto ->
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
            Ueberschrift("Darstellung")
            Column(Modifier.selectableGroup()) {
                for ((wahl, name) in listOf(
                    Modus.SYSTEM to "Wie das System",
                    Modus.HELL to "Hell",
                    Modus.DUNKEL to "Dunkel",
                )) {
                    ListItem(
                        headlineContent = { Text(name) },
                        leadingContent = { RadioButton(selected = modus == wahl, onClick = null) },
                        modifier =
                            Modifier.selectable(selected = modus == wahl, role = Role.RadioButton) {
                                aktionen.darstellung(wahl)
                            },
                    )
                }
            }
        }
    }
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
