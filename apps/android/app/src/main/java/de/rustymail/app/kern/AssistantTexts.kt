package de.rustymail.app.kern

import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import de.rustymail.core.AssistantSource
import java.net.URI
import java.net.URISyntaxException

/*
 * What the assistant pages say, as on the desktop (assistent_seite.rs, #11762):
 * at every source, where the text of the mails goes — only that, no promises
 * about what happens to it there (Bastian, 22.12.2026). Claude (subscription)
 * exists only on a computer and does not appear here.
 */

/** Anthropic's models to choose from; the first is the default (Bastian, 22.12.2026: „Sonnet 5.5“). */
val CLAUDE_MODELS =
    listOf(
        "claude-sonnet-5-5" to "Sonnet 5.5",
        "claude-opus-5-5" to "Opus 5.5",
        "claude-haiku-5-5" to "Haiku 5.5",
    )

/** The sentence beside the consent: where the text of the mails goes. `null`: nowhere (off). */
fun targetSentence(
    texts: Texts,
    source: AssistantSource,
): String? =
    when (source) {
        is AssistantSource.Off -> {
            null
        }

        is AssistantSource.Anthropic -> {
            texts.get(R.string.assistant_target_anthropic)
        }

        is AssistantSource.Ollama -> {
            if (onThisDevice(source.address)) {
                texts.get(R.string.assistant_target_ollama_this_device, source.address)
            } else {
                texts.get(R.string.assistant_target_ollama_remote, source.address)
            }
        }

        // Only a computer can choose this; a phone shares no database with one.
        is AssistantSource.ClaudeSubscription -> {
            null
        }
    }

/** Who wrote a suggestion, for the label above a summary. */
fun origin(
    texts: Texts,
    source: AssistantSource,
): String? =
    when (source) {
        is AssistantSource.Anthropic -> texts.get(R.string.origin_claude)
        is AssistantSource.Ollama -> texts.get(R.string.origin_ollama, source.model)
        is AssistantSource.Off, is AssistantSource.ClaudeSubscription -> null
    }

/**
 * Is the address on this device? Only what is certain without a lookup:
 * `localhost`, 127.0.0.0/8 and `::1`, as in the core. A name that happens to
 * point here does not count — better once too often „geht an“.
 */
fun onThisDevice(address: String): Boolean {
    val host =
        try {
            URI(address.trim()).host
        } catch (_: URISyntaxException) {
            null
        } ?: return false
    val bare = host.removePrefix("[").removeSuffix("]")
    return bare.equals("localhost", ignoreCase = true) || LOOPBACK_V4.matches(bare) || bare == "::1"
}

private val LOOPBACK_V4 = Regex("""127(\.\d{1,3}){3}""")
