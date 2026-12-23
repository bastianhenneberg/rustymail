package de.rustymail.app.einstellungen

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.CLAUDE_MODELS
import de.rustymail.app.kern.targetSentence
import de.rustymail.app.ui.langeZeit
import de.rustymail.app.ui.texts
import de.rustymail.core.AssistantSource

/**
 * Where the assistant gets its suggestions, and which accounts it may read.
 * At every source the page says where the text of the mails goes.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AssistantScreen(
    state: AssistantState,
    actions: AssistantActions,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.assistant)) },
                navigationIcon = {
                    IconButton(onClick = actions::back) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
            )
        },
    ) { inner ->
        Column(Modifier.padding(inner).fillMaxSize().verticalScroll(rememberScrollState())) {
            Note(stringResource(R.string.assistant_page_hint))
            Heading(stringResource(R.string.source))
            Note(stringResource(R.string.source_explained))
            Choices(
                listOf(
                    SourceChoice.OFF to stringResource(R.string.off),
                    SourceChoice.CLAUDE to stringResource(R.string.claude_api_key),
                    SourceChoice.OLLAMA to "Ollama",
                ),
                state.choice,
                actions::choose,
            )
            when (state.choice) {
                SourceChoice.CLAUDE -> ClaudeSection(state, actions)
                SourceChoice.OLLAMA -> OllamaSection(state, actions)
                SourceChoice.OFF -> Unit
            }
            state.feedback?.let { FeedbackLine(it) }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Accounts(state, actions)
        }
    }
}

@Composable
private fun ClaudeSection(
    state: AssistantState,
    actions: AssistantActions,
) {
    Heading(stringResource(R.string.model))
    Choices(CLAUDE_MODELS, state.claudeModel, actions::claudeModel)
    var key by rememberSaveable { mutableStateOf("") }
    if (state.keyStored) {
        ListItem(
            headlineContent = { Text(stringResource(R.string.api_key_stored)) },
            supportingContent = { Text(stringResource(R.string.api_key_stored_explained)) },
            trailingContent = {
                OutlinedButton(onClick = actions::removeKey) { Text(stringResource(R.string.remove)) }
            },
        )
    }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
            key,
            { key = it },
            label = { Text(stringResource(if (state.keyStored) R.string.new_api_key else R.string.api_key)) },
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
            modifier = Modifier.weight(1f),
        )
        Button(
            onClick = {
                actions.storeKey(key)
                key = ""
            },
            enabled = key.isNotBlank(),
        ) { Text(stringResource(R.string.save)) }
    }
    targetSentence(texts(), AssistantSource.Anthropic(state.claudeModel))?.let { Note(it) }
}

@Composable
private fun OllamaSection(
    state: AssistantState,
    actions: AssistantActions,
) {
    OutlinedTextField(
        state.ollamaAddress,
        actions::ollamaAddress,
        label = { Text(stringResource(R.string.address)) },
        placeholder = { Text("http://192.168.1.20:11434") }, // i18n: keep — an example address
        supportingText = state.ollamaHint?.let { { Text(it) } },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
    )
    Row(
        Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedButton(
            onClick = actions::fetchModels,
            enabled = state.ollamaAddress.isNotBlank() && !state.fetchingModels,
        ) { Text(stringResource(R.string.fetch_models)) }
        if (state.fetchingModels) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
    }
    val saved = (state.source as? AssistantSource.Ollama)?.takeIf { it.address == state.ollamaAddress.trim() }
    val models = state.ollamaModels.ifEmpty { listOfNotNull(saved?.model) }
    if (models.isNotEmpty()) ModelMenu(models, saved?.model, actions::ollamaModel)
    val texts = texts()
    saved?.let { targetSentence(texts, it) }?.let { Note(it) }
}

@Composable
private fun Accounts(
    state: AssistantState,
    actions: AssistantActions,
) {
    Heading(stringResource(R.string.accounts))
    Note(stringResource(R.string.assistant_accounts_hint))
    val texts = texts()
    val off = state.source == AssistantSource.Off
    state.accounts.forEach { account ->
        val since = state.consent[account.id]
        ListItem(
            headlineContent = { Text(account.label) },
            supportingContent = {
                Text(
                    listOfNotNull(
                        account.address.takeIf { it != account.label },
                        since?.let { texts.get(R.string.assistant_consent_since, langeZeit(texts, it)) },
                    ).joinToString("\n"),
                )
            },
            trailingContent = { Switch(checked = since != null, onCheckedChange = null) },
            modifier =
                Modifier.toggleable(
                    value = since != null,
                    enabled = !off || since != null,
                    role = Role.Switch,
                ) { actions.consent(account.id, it) },
        )
    }
    if (state.accounts.isEmpty()) Note(stringResource(R.string.no_account_yet))
    if (off) Note(stringResource(R.string.pick_source_first))
}

/** An Ollama often has many models: a menu, not a long list. The choice applies at once. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ModelMenu(
    models: List<String>,
    chosen: String?,
    choose: (String) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(
        expanded = open,
        onExpandedChange = { open = it },
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        OutlinedTextField(
            chosen.orEmpty(),
            {},
            readOnly = true,
            label = { Text(stringResource(R.string.model)) },
            placeholder = { Text(stringResource(R.string.choose_model)) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = open) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().menuAnchor(ExposedDropdownMenuAnchorType.PrimaryNotEditable),
        )
        ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            models.forEach { model ->
                DropdownMenuItem(
                    text = { Text(model) },
                    onClick = {
                        open = false
                        choose(model)
                    },
                )
            }
        }
    }
}

/** One of several; the choice applies at once. */
@Composable
private fun <T> Choices(
    options: List<Pair<T, String>>,
    chosen: T?,
    choose: (T) -> Unit,
) {
    Column(Modifier.selectableGroup()) {
        for ((option, name) in options) {
            ListItem(
                headlineContent = { Text(name) },
                leadingContent = { RadioButton(selected = chosen == option, onClick = null) },
                modifier = Modifier.selectable(selected = chosen == option, role = Role.RadioButton) { choose(option) },
            )
        }
    }
}

@Composable
private fun FeedbackLine(feedback: Feedback) {
    Text(
        feedback.text,
        style = MaterialTheme.typography.bodyMedium,
        color = if (feedback.good) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
        modifier =
            Modifier
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
    )
}

@Composable
private fun Heading(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 16.dp, top = 16.dp, bottom = 4.dp),
    )
}

@Composable
private fun Note(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    )
}
