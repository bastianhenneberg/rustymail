package de.rustymail.app.schreiben

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.schreiben.editor.Editorflaeche
import de.rustymail.app.schreiben.editor.Schreibeditor

/**
 * Der formatierte Text im selben Rahmen wie An und Betreff; leer steht
 * „Nachricht“ darin (#11622). Ohne beides sah man nicht, wohin man schreibt.
 */
@Composable
internal fun Nachrichtenfeld(
    editor: Schreibeditor,
    beiHtml: (String) -> Unit,
) {
    val farben = MaterialTheme.colorScheme
    var fokus by remember { mutableStateOf(false) }
    val unberuehrt by remember(editor) { derivedStateOf { editor.istUnberuehrt() } }
    Box(
        Modifier
            .onFocusChanged { fokus = it.hasFocus }
            .border(
                if (fokus) {
                    OutlinedTextFieldDefaults.FocusedBorderThickness
                } else {
                    OutlinedTextFieldDefaults.UnfocusedBorderThickness
                },
                if (fokus) farben.primary else farben.outline,
                OutlinedTextFieldDefaults.shape,
            ).padding(horizontal = 16.dp, vertical = 12.dp),
        propagateMinConstraints = true,
    ) {
        if (unberuehrt) {
            Text(
                stringResource(R.string.message),
                style = MaterialTheme.typography.bodyLarge,
                color = farben.onSurfaceVariant,
                // Der Abstand des Textfelds darüber. Für Bildschirmleser heißt das Feld selbst so.
                modifier = Modifier.padding(vertical = 4.dp).semantics { hideFromAccessibility() },
            )
        }
        Editorflaeche(editor, beiHtml)
    }
}

/**
 * Die Felder untereinander; die [nachricht] bekommt mindestens den Platz, den
 * die anderen bis zum unteren Rand lassen. Ein `weight` täte das in einer
 * rollenden Spalte auch, schnitte aber längeren Text ab.
 */
@Composable
internal fun Nachrichtfuellend(
    modifier: Modifier,
    oben: @Composable () -> Unit,
    nachricht: @Composable () -> Unit,
    unten: @Composable () -> Unit,
) {
    Layout(listOf(oben, nachricht, unten), modifier) { (obere, mittlere, untere), grenzen ->
        val frei = grenzen.copy(minHeight = 0)
        val kopf = obere.map { it.measure(frei) }
        val fuss = untere.map { it.measure(frei) }
        val rest = grenzen.minHeight - (kopf + fuss).sumOf { it.height }
        val mitte = mittlere.map { it.measure(frei.copy(minHeight = maxOf(rest, MINDESTHOEHE.roundToPx()))) }
        val alle = kopf + mitte + fuss
        layout(grenzen.maxWidth, alle.sumOf { it.height }) {
            var y = 0
            for (teil in alle) {
                teil.placeRelative(0, y)
                y += teil.height
            }
        }
    }
}

/** Auch über der Tastatur bleibt das Feld ein Feld; die Maske rollt dann. */
private val MINDESTHOEHE = 240.dp
