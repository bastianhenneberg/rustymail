package de.rustymail.app.navigation

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import de.rustymail.app.AppGraph
import de.rustymail.app.einstellungen.AssistantActions
import de.rustymail.app.einstellungen.AssistantScreen
import de.rustymail.app.einstellungen.AssistantViewModel
import de.rustymail.app.einstellungen.SourceChoice
import de.rustymail.app.lesen.AttachmentViewModel
import de.rustymail.app.lesen.startHandover
import java.io.File

// The assistant's page and the attachments' handover: pages and helpers beside the main graph.

@Composable
internal fun Assistant(
    graph: AppGraph,
    navigation: AppViewModel,
) {
    val assistant = viewModel { AssistantViewModel(graph.kern, texts = graph.texts) }
    val state by assistant.state.collectAsStateWithLifecycle()
    val actions =
        remember(assistant) {
            object : AssistantActions {
                override fun back() = navigation.zurueck()

                override fun choose(choice: SourceChoice) = assistant.choose(choice)

                override fun claudeModel(model: String) = assistant.claudeModel(model)

                override fun storeKey(key: String) = assistant.storeKey(key)

                override fun removeKey() = assistant.removeKey()

                override fun ollamaAddress(address: String) = assistant.ollamaAddress(address)

                override fun fetchModels() = assistant.fetchModels()

                override fun ollamaModel(model: String) = assistant.ollamaModel(model)

                override fun consent(
                    kontoId: String,
                    on: Boolean,
                ) = assistant.consent(kontoId, on)
            }
        }
    AssistantScreen(state, actions)
}

/** Attachments of the open conversation: fetched by the core, handed to another app here. */
@Composable
internal fun attachments(graph: AppGraph): AttachmentViewModel {
    val context = LocalContext.current
    val attachments =
        viewModel {
            AttachmentViewModel(
                graph.kern,
                File(context.cacheDir, "attachments"),
                texts = graph.texts,
            )
        }
    LaunchedEffect(attachments) {
        attachments.handover.collect { handover ->
            if (!startHandover(context, handover)) attachments.noApp(handover.file.name)
        }
    }
    return attachments
}
