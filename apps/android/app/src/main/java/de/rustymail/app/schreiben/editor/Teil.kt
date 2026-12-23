package de.rustymail.app.schreiben.editor

import de.rustymail.core.ComposeBlock

/**
 * Ein Stück des Editors: bearbeitbarer Text oder ein bewahrter Block
 * (Tabelle, Layout einer Signatur), der als Ganzes stehen bleibt.
 */
sealed interface Teil {
    data class Text(
        val formtext: Formtext,
    ) : Teil

    data class Bewahrt(
        val block: ComposeBlock,
    ) : Teil
}
