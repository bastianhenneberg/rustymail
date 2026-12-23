package de.rustymail.app.schreiben.editor

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.content.MediaType
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.content.hasMediaType
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldDecorator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.lesen.Abschottung
import de.rustymail.app.lesen.Mailblatt
import de.rustymail.app.ui.zusatzfarben

/**
 * Die Schreibfläche des formatierten Editors: Textfelder und dazwischen
 * bewahrte Blöcke. Wie die Felder aussehen, legt [darstellen] fest; hier
 * werden sie an Compose gehängt — samt Einfügen aus der Zwischenablage:
 * HTML geht bereinigt durch den Kern ([beiHtml]), Text bleibt Text.
 */
@Composable
fun Editorflaeche(
    editor: Schreibeditor,
    beiHtml: (String) -> Unit,
    modifier: Modifier = Modifier,
    beschriftung: String = stringResource(R.string.message),
) {
    val kontext = LocalContext.current
    DisposableEffect(editor, kontext) {
        val ablage = kontext.getSystemService(ClipboardManager::class.java)
        val horcher = ClipboardManager.OnPrimaryClipChangedListener { ablageBereinigen(ablage, editor) }
        ablage?.addPrimaryClipChangedListener(horcher)
        onDispose { ablage?.removePrimaryClipChangedListener(horcher) }
    }
    // Das Feld, das nach einem Tipp unter den Text den Fokus bekommt. Erst nach
    // dem Zeichnen: Ein Absatz unter einer Tabelle entsteht mit dem Tipp.
    var fokusFuer by remember(editor) { mutableStateOf<Formatfeld?>(null) }
    val fokus = remember(editor) { FocusRequester() }
    val tastatur = LocalSoftwareKeyboardController.current
    Column(modifier) {
        for (teil in editor.teile) {
            when (teil) {
                is Editorteil.Feld -> {
                    val zielFokus = fokus.takeIf { teil.feld === fokusFuer }
                    Textteil(editor, teil.feld, beiHtml, beschriftung, zielFokus)
                }

                is Editorteil.Bewahrt -> {
                    Bewahrtteil(editor, teil)
                }
            }
        }
        // Der Rest der Fläche unter dem Text: Ein Tipp dorthin schreibt am Ende
        // weiter, wie in jedem Textfeld. Für Bildschirmleser nichts Eigenes — das
        // Textfeld ist selbst erreichbar.
        Box(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .pointerInput(editor) { detectTapGestures { fokusFuer = editor.ansEnde() } },
        )
    }
    LaunchedEffect(fokusFuer) {
        if (fokusFuer != null) {
            fokus.requestFocus()
            // Hatte das Feld den Fokus schon (Tastatur nur geschlossen), öffnet
            // das Anfordern allein sie nicht wieder.
            tastatur?.show()
            fokusFuer = null
        }
    }
}

/**
 * Kopieren und Ausschneiden legen den dargestellten Text in die
 * Zwischenablage — mit Listenmarken und unsichtbaren Absatzumbrüchen.
 * Stammt der neue Inhalt aus einem Feld des Editors, wird er dort durch
 * schlichten Text ersetzt ([Formatfeld.ablagetext]). Compose erlaubt keine
 * eigene `LocalClipboard`: sein Kontextmenü verlangt die der Plattform.
 */
private fun ablageBereinigen(
    ablage: ClipboardManager?,
    editor: Schreibeditor,
) {
    val clip = ablage?.primaryClip?.takeIf { it.itemCount == 1 }
    val text =
        clip
            ?.getItemAt(0)
            ?.text
            ?.toString()
            .orEmpty()
    val feld =
        editor.teile
            .filterIsInstance<Editorteil.Feld>()
            .map { it.feld }
            .firstOrNull { text.isNotEmpty() && it.ausgabe.sichtbar.contains(text) }
    if (clip == null || feld == null) return
    val schlicht = feld.ablagetext(text)
    // Danach meldet sich die Ablage wieder; dann ist nichts mehr zu tun.
    if (schlicht != text) ablage.setPrimaryClip(ClipData.newPlainText(clip.description.label, schlicht))
}

// contentReceiver ist der Weg, eingefügtes HTML zu sehen, bevor das Textfeld
// es zu Text macht. Er ist in foundation 1.12 noch als experimentell markiert.
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Textteil(
    editor: Schreibeditor,
    feld: Formatfeld,
    beiHtml: (String) -> Unit,
    beschriftung: String,
    fokus: FocusRequester?,
) {
    val farben = MaterialTheme.colorScheme
    val verweisfarbe = zusatzfarben.verweis
    val dunkel = isSystemInDarkTheme()
    val dichte = LocalDensity.current
    val schrift = MaterialTheme.typography.bodyLarge
    val html by rememberUpdatedState(beiHtml)
    var breiteDp by remember(feld) { mutableFloatStateOf(0f) }
    // Hier gelesen, nicht erst im SideEffect: Nur so setzt eine neue Breite
    // den Stil neu (dort gelesen beobachtet Compose sie nicht).
    val breite = breiteDp
    SideEffect {
        val stil =
            Feldstil(
                schrift = schrift.fontSize.value,
                zeilenhoehe = schrift.lineHeight,
                dichte = dichte,
                verweisfarbe = verweisfarbe,
                markenfarbe = farben.onSurfaceVariant,
                textfarbe = farben.onSurface,
                dunkel = dunkel,
                gapColor = farben.tertiaryContainer,
                breiteDp = breite,
                bildmasse = editor::bildmasse,
            )
        if (feld.stil != stil) feld.stil = stil
    }
    val einfuegen =
        remember(feld) {
            htmlEmpfaenger { htmlText ->
                editor.aktiv = feld
                html(htmlText)
            }
        }
    LaunchedEffect(feld) { snapshotFlow { feld.zustand.text }.collect { feld.nachziehen() } }
    BasicTextField(
        state = feld.zustand,
        inputTransformation = feld.eingabe,
        outputTransformation = feld.darstellung,
        // Die Zeilenhöhe steht in den Absätzen (siehe absaetzeDarstellen): Hier
        // gesetzt, zwänge Compose auch eine Zeile mit Bild auf sie.
        textStyle = schrift.copy(color = farben.onSurface, lineHeight = TextUnit.Unspecified),
        cursorBrush = SolidColor(farben.primary),
        onTextLayout = { ergebnis -> feld.layout = ergebnis },
        decorator =
            TextFieldDecorator { inneres ->
                Box(Modifier.ueberlagerung(feld, farben.outline, editor::grafik)) { inneres() }
            },
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .padding(vertical = 4.dp)
                .onSizeChanged { breiteDp = it.width / dichte.density }
                .then(if (fokus != null) Modifier.focusRequester(fokus) else Modifier)
                .onFocusChanged { if (it.isFocused) editor.aktiv = feld }
                .contentReceiver(einfuegen)
                .semantics { contentDescription = beschriftung },
    )
}

/** Nimmt eingefügtes HTML ab und gibt es [weiter]; alles andere fügt das Textfeld selbst ein. */
@OptIn(ExperimentalFoundationApi::class)
private fun htmlEmpfaenger(weiter: (String) -> Unit) =
    ReceiveContentListener { inhalt ->
        val clip = inhalt.clipEntry.clipData
        val htmlText =
            if (inhalt.hasMediaType(MediaType.HtmlText)) {
                (0 until clip.itemCount).firstNotNullOfOrNull { clip.getItemAt(it).htmlText }
            } else {
                null
            }
        if (htmlText == null) {
            inhalt
        } else {
            weiter(htmlText)
            null
        }
    }

/** Eine Tabelle oder ein Layout: steht, wie es ist, und geht nur als Ganzes. */
@Composable
private fun Bewahrtteil(
    editor: Schreibeditor,
    teil: Editorteil.Bewahrt,
) {
    val html = (teil.block.kind as? de.rustymail.core.BlockKind.Preserved)?.html ?: return
    val form = MaterialTheme.shapes.small
    // Im Zitat eingerückt, mit denselben Balken wie der Text davor und danach.
    val tiefe = teil.block.quote.toInt()
    val balken = MaterialTheme.colorScheme.outline
    Column(
        Modifier
            .fillMaxWidth()
            .drawBehind {
                for (ebene in 0 until tiefe) {
                    drawRect(
                        balken,
                        topLeft = Offset((ebene * ZITATEINZUG_DP + 2f).dp.toPx(), 0f),
                        size = Size(3.dp.toPx(), size.height),
                    )
                }
            }.padding(start = (tiefe * ZITATEINZUG_DP).dp, top = 4.dp, bottom = 4.dp)
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, form),
    ) {
        val dokument =
            remember(html) {
                Abschottung.dokument(
                    "<!DOCTYPE html><html><head><style>img{max-width:100%;height:auto}</style></head>" +
                        "<body style=\"margin:8px;background:#fff\">$html</body></html>",
                    fremdeErlaubt = false,
                )
            }
        Box(Modifier.background(androidx.compose.ui.graphics.Color.White, RoundedCornerShape(4.dp))) {
            Mailblatt(
                dokument,
                dunkel = false,
                anfrage = { adresse ->
                    Abschottung.antworten(
                        adresse,
                        fremdeErlaubt = false,
                        inline = { kennung ->
                            editor.bild(kennung)?.let { Abschottung.Bild(it.mediaType, it.content) }
                        },
                        fremd = { null },
                    )
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp, max = 260.dp),
            ) { _ -> }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
            Text(
                stringResource(R.string.kept_as_is),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f).padding(8.dp),
            )
            if (editor.teile.getOrNull(editor.teile.indexOf(teil) + 1) !is Editorteil.Feld) {
                TextButton(onClick = { editor.absatzDanach(teil) }) { Text(stringResource(R.string.text_below)) }
            }
            TextButton(onClick = { editor.bewahrtEntfernen(teil) }) { Text(stringResource(R.string.remove)) }
        }
    }
}
