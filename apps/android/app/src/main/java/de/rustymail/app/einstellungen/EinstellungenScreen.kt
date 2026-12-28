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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.MailFont
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.ReadingOrder
import de.rustymail.app.push.PushState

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
                title = { Text(stringResource(R.string.settings)) },
                navigationIcon = {
                    IconButton(onClick = aktionen::zurueck) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
            )
        },
    ) { innen ->
        Column(Modifier.padding(innen).fillMaxSize().verticalScroll(rememberScrollState())) {
            Ueberschrift(stringResource(R.string.accounts))
            kernstand.konten.forEach { konto ->
                ListItem(
                    headlineContent = { Text(konto.label) },
                    supportingContent = { if (konto.address != konto.label) Text(konto.address) },
                    trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
                    modifier = Modifier.selectable(selected = false, role = Role.Button) { aktionen.konto(konto.id) },
                )
            }
            ListItem(
                headlineContent = { Text(stringResource(R.string.add_account)) },
                leadingContent = { Icon(Icons.Filled.Add, contentDescription = null) },
                modifier =
                    Modifier
                        .selectable(selected = false, role = Role.Button, onClick = aktionen::kontoHinzufuegen),
            )
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            ListItem(
                headlineContent = { Text(stringResource(R.string.assistant)) },
                supportingContent = { Text(stringResource(R.string.assistant_settings_hint)) },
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
            Ueberschrift(stringResource(R.string.about_rustymail))
            ListItem(
                headlineContent = { Text(stringResource(R.string.version)) },
                supportingContent = { Text(version) },
            )
        }
    }
}

/** How the app looks and reads: light/dark, colours, the order in a conversation. Each choice applies at once. */
@Composable
private fun Aussehenwahl(
    aussehen: Aussehen,
    aktionen: EinstellungenAktionen,
) {
    Ueberschrift(stringResource(R.string.appearance))
    Auswahl(
        listOf(
            Modus.SYSTEM to stringResource(R.string.appearance_system),
            Modus.HELL to stringResource(R.string.appearance_light),
            Modus.DUNKEL to stringResource(R.string.appearance_dark),
        ),
        aussehen.modus,
        aktionen::darstellung,
    )
    Ueberschrift(stringResource(R.string.color_scheme))
    Auswahl(
        listOf(
            Farbschema.STANDARD to stringResource(R.string.color_scheme_standard),
            Farbschema.BIENENSTOCK to stringResource(R.string.color_scheme_beehive),
        ),
        aussehen.farbschema,
        aktionen::farbschema,
    )
    HorizontalDivider(Modifier.padding(vertical = 8.dp))
    Ueberschrift(stringResource(R.string.conversations))
    Auswahl(
        listOf(
            ReadingOrder.OLDEST_FIRST to stringResource(R.string.oldest_message_on_top),
            ReadingOrder.NEWEST_FIRST to stringResource(R.string.newest_message_on_top),
        ),
        aussehen.readingOrder,
        aktionen.reading::order,
    )
    Ueberschrift(stringResource(R.string.attachments_place))
    Auswahl(
        listOf(
            AttachmentPlace.ABOVE to stringResource(R.string.attachments_above),
            AttachmentPlace.BELOW to stringResource(R.string.attachments_below),
        ),
        aussehen.attachmentPlace,
        aktionen.reading::attachments,
    )
    Ueberschrift(stringResource(R.string.mail_font))
    Text(
        stringResource(R.string.mail_font_hint),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
    Auswahl(
        listOf(
            MailFont.SANS_SERIF to stringResource(R.string.font_sans),
            MailFont.SERIF to stringResource(R.string.font_serif),
        ),
        aussehen.mailFont,
        aktionen.reading::font,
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
    Ueberschrift(stringResource(R.string.notifications))
    ListItem(
        headlineContent = { Text(stringResource(R.string.on_new_mail)) },
        supportingContent = {
            Text(stringResource(R.string.on_new_mail_explained))
        },
        trailingContent = { Switch(checked = meldestand.an, onCheckedChange = null) },
        modifier =
            Modifier.toggleable(value = meldestand.an, role = Role.Switch) {
                aktionen.benachrichtigungen(it)
            },
    )
    if (meldestand.an && !meldestand.erlaubt) {
        ListItem(
            headlineContent = { Text(stringResource(R.string.notifications_not_allowed)) },
            trailingContent = { TextButton(onClick = aktionen::erlauben) { Text(stringResource(R.string.allow)) } },
        )
    }
    if (meldestand.an && meldestand.erlaubt) Push(meldestand.push, aktionen.push)
}

/** New mail while the app is closed. Without a distributor or without a JMAP account it says what is missing. */
@Composable
private fun Push(
    push: PushState,
    actions: PushActions,
) {
    val possible = push.jmap && push.installed.isNotEmpty()
    val app = push.distributor?.label
    val explained =
        when {
            !push.jmap && push.imap -> stringResource(R.string.push_not_for_imap)
            push.installed.isEmpty() -> stringResource(R.string.push_needs_distributor)
            app == null -> stringResource(R.string.push_choose_distributor)
            else -> stringResource(R.string.push_through, app)
        }
    ListItem(
        headlineContent = { Text(stringResource(R.string.push_while_closed)) },
        supportingContent = { Text(explained) },
        trailingContent = { Switch(checked = possible && push.on, onCheckedChange = null, enabled = possible) },
        modifier =
            Modifier.toggleable(value = possible && push.on, enabled = possible, role = Role.Switch) {
                actions.switch(it)
            },
    )
    if (!possible || !push.on) return
    if (push.installed.size > 1) {
        Auswahl(
            push.installed.map { it.packageName to it.label },
            push.distributor?.packageName.orEmpty(),
            actions::choose,
        )
    }
    push.problem?.let {
        ListItem(headlineContent = { Text(it, color = MaterialTheme.colorScheme.error) })
    }
    if (push.imap) {
        ListItem(supportingContent = { Text(stringResource(R.string.push_not_for_imap)) }, headlineContent = {})
    }
}

@Composable
private fun Bilderfreigaben(
    absender: List<String>,
    entfernen: (String) -> Unit,
) {
    Ueberschrift(stringResource(R.string.load_images_automatically))
    absender.forEach { adresse ->
        ListItem(
            headlineContent = { Text(adresse) },
            trailingContent = {
                IconButton(onClick = { entfernen(adresse) }) {
                    Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.remove_item, adresse))
                }
            },
        )
    }
    Text(
        if (absender.isEmpty()) {
            stringResource(R.string.no_approved_sender)
        } else {
            stringResource(R.string.approved_senders_learn)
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
