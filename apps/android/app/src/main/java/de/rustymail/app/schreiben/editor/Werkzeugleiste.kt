package de.rustymail.app.schreiben.editor

import android.content.ClipboardManager
import android.content.Context
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.rustymail.app.R
import de.rustymail.app.ui.fotoLesen
import de.rustymail.core.BlockKind
import de.rustymail.core.DraftFile
import de.rustymail.core.FontSize
import de.rustymail.core.TextAlign

/** Dieselben Farben wie auf dem Desktop. */
private val FARBEN =
    listOf(
        R.string.color_black to "#000000",
        R.string.color_grey to "#666666",
        R.string.color_red to "#c0392b",
        R.string.color_orange to "#d35400",
        R.string.color_green to "#27ae60",
        R.string.color_blue to "#2563eb",
        R.string.color_purple to "#8e44ad",
        R.string.color_brown to "#8b5a2b",
    )

/**
 * Die Leiste über der Tastatur: waagrecht zu schieben, wie bei den
 * Mail-Apps der Plattform. Sie wirkt auf das Feld mit dem Fokus und zeigt,
 * was an der Schreibmarke gilt.
 */
@Composable
fun Werkzeugleiste(
    editor: Schreibeditor,
    bildEinfuegen: (DraftFile) -> Unit,
    modifier: Modifier = Modifier,
    /** The assistant's button, in front so that it shows without scrolling. */
    assistant: (@Composable () -> Unit)? = null,
) {
    val feld = editor.aktiv
    // Gelesen, damit die Leiste nach jeder Änderung und Bewegung der Marke stimmt.
    editor.fassung
    feld?.fassung
    feld?.zustand?.selection
    val form = feld?.formAnMarke() ?: Zeichenform.SCHLICHT
    val block = feld?.blockAnMarke() ?: Blockform.ABSATZ
    var verweisZeigen by remember { mutableStateOf(false) }
    val kontext = LocalContext.current
    val bildWahl =
        rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
            uri?.let { fotoLesen(kontext, it) }?.let(bildEinfuegen)
        }
    Surface(modifier.fillMaxWidth(), tonalElevation = 3.dp) {
        Column {
            HorizontalDivider()
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                assistant?.let {
                    it()
                    Trenner()
                }
                Knopf(Symbole.rueckgaengig, stringResource(R.string.undo), an = false, frei = editor.kannZurueck) {
                    editor.rueckgaengig()
                }
                Knopf(Symbole.wiederholen, stringResource(R.string.redo), an = false, frei = editor.kannVor) {
                    editor.wiederholen()
                }
                Trenner()
                Zeichenknoepfe(editor, form)
                Trenner()
                Absatzknoepfe(editor, block)
                Trenner()
                Knopf(Symbole.verweis, stringResource(R.string.link), form.verweis != null) { verweisZeigen = true }
                Knopf(Symbole.bild, stringResource(R.string.insert_image), an = false) {
                    bildWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
                Knopf(Symbole.formatWeg, stringResource(R.string.clear_formatting), an = false) {
                    editor.anwenden { von, bis -> formatierungEntfernen(von, bis).let { null } }
                }
            }
        }
    }
    if (verweisZeigen && feld != null) {
        Verweisdialog(feld, editor) { verweisZeigen = false }
    }
}

/** Was für Zeichen gilt: B, I, U, S und Farbe. */
@Composable
private fun Zeichenknoepfe(
    editor: Schreibeditor,
    form: Zeichenform,
) {
    Buchstabe("B", stringResource(R.string.bold), form.fett, TextStyle(fontWeight = FontWeight.Bold)) {
        editor.merkmal(Merkmal.FETT)
    }
    Buchstabe("I", stringResource(R.string.italic), form.kursiv, TextStyle(fontStyle = FontStyle.Italic)) {
        editor.merkmal(Merkmal.KURSIV)
    }
    val unter = TextStyle(textDecoration = TextDecoration.Underline)
    Buchstabe("U", stringResource(R.string.underlined), form.unterstrichen, unter) {
        editor.merkmal(Merkmal.UNTERSTRICHEN)
    }
    val durch = TextStyle(textDecoration = TextDecoration.LineThrough)
    Buchstabe("S", stringResource(R.string.strikethrough), form.durchgestrichen, durch) {
        editor.merkmal(Merkmal.DURCHGESTRICHEN)
    }
    Farbwahl(form.farbe) { farbe -> editor.anwenden { von, bis -> farbeSetzen(von, bis, farbe).let { null } } }
}

/** Was für Absätze gilt: Art und Größe, Listen, Einzug, Zitat, Ausrichtung. */
@Composable
private fun Absatzknoepfe(
    editor: Schreibeditor,
    block: Blockform,
) {
    Absatzwahl(block, editor)
    Knopf(Symbole.aufzaehlung, stringResource(R.string.bulleted_list), block.art is BlockKind.Bullet) {
        editor.anwenden { von, bis -> absatzformSetzen(von, bis, Absatzform.Aufzaehlung).let { null } }
    }
    Knopf(Symbole.nummeriert, stringResource(R.string.numbered_list), block.art is BlockKind.Numbered) {
        editor.anwenden { von, bis -> absatzformSetzen(von, bis, Absatzform.Nummeriert).let { null } }
    }
    Knopf(Symbole.ausruecken, stringResource(R.string.outdent), an = false, frei = block.listenebene != null) {
        editor.anwenden { von, bis -> einruecken(von, bis, -1).let { null } }
    }
    Knopf(Symbole.einruecken, stringResource(R.string.indent), an = false, frei = block.listenebene != null) {
        editor.anwenden { von, bis -> einruecken(von, bis, 1).let { null } }
    }
    Knopf(Symbole.zitat, stringResource(R.string.block_quote), block.zitat > 0u) {
        editor.anwenden { von, bis -> zitatUmschalten(von, bis).let { null } }
    }
    Ausrichtungswahl(block.ausrichtung) { wo ->
        editor.anwenden { von, bis -> ausrichtungSetzen(von, bis, wo).let { null } }
    }
}

@Composable
private fun Trenner() {
    Box(
        Modifier
            .padding(horizontal = 4.dp)
            .size(width = 1.dp, height = 24.dp)
            .background(MaterialTheme.colorScheme.outlineVariant),
    )
}

@Composable
private fun Knopf(
    symbol: ImageVector,
    name: String,
    an: Boolean,
    frei: Boolean = true,
    aktion: () -> Unit,
) {
    IconToggleButton(checked = an, onCheckedChange = { aktion() }, enabled = frei) {
        Icon(symbol, contentDescription = name)
    }
}

@Composable
private fun Buchstabe(
    zeichen: String,
    name: String,
    an: Boolean,
    stil: TextStyle,
    aktion: () -> Unit,
) {
    IconToggleButton(
        checked = an,
        onCheckedChange = { aktion() },
        // Für Bildschirmleser der Name, nicht der Buchstabe.
        modifier = Modifier.clearAndSetSemantics { contentDescription = name },
    ) {
        Text(
            zeichen,
            style =
                MaterialTheme.typography.titleMedium
                    .merge(stil)
                    .merge(TextStyle(fontSize = 18.sp)),
        )
    }
}

@Composable
private fun Farbwahl(
    jetzt: String?,
    setzen: (String?) -> Unit,
) {
    var offen by remember { mutableStateOf(false) }
    Box {
        IconToggleButton(checked = jetzt != null, onCheckedChange = { offen = true }) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text("A", style = MaterialTheme.typography.titleMedium)
                Box(
                    Modifier
                        .size(width = 16.dp, height = 3.dp)
                        .background(jetzt?.let { farbeLesen(it) } ?: MaterialTheme.colorScheme.onSurface),
                )
            }
        }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            DropdownMenuItem(text = { Text(stringResource(R.string.color_default)) }, onClick = {
                offen = false
                setzen(null)
            })
            for ((name, wert) in FARBEN) {
                DropdownMenuItem(
                    text = { Text(stringResource(name)) },
                    leadingIcon = {
                        Box(
                            Modifier
                                .size(20.dp)
                                .background(farbeLesen(wert) ?: Color.Black, CircleShape)
                                .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
                        )
                    },
                    onClick = {
                        offen = false
                        setzen(wert)
                    },
                )
            }
        }
    }
}

@Composable
private fun Absatzwahl(
    block: Blockform,
    editor: Schreibeditor,
) {
    var offen by remember { mutableStateOf(false) }
    val art = block.art
    val kurz =
        when {
            art is BlockKind.Heading -> "H${art.level}"
            block.groesse == FontSize.SMALL -> stringResource(R.string.size_small)
            block.groesse == FontSize.LARGE -> stringResource(R.string.size_large)
            else -> stringResource(R.string.text)
        }
    Box {
        TextButton(onClick = { offen = true }) { Text(kurz) }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            @Composable
            fun wahl(
                name: String,
                stil: TextStyle,
                aktion: Formtext.(Int, Int) -> Unit,
            ) = DropdownMenuItem(text = { Text(name, style = stil) }, onClick = {
                offen = false
                editor.anwenden { von, bis -> aktion(von, bis).let { null } }
            })
            val t = MaterialTheme.typography
            listOf(t.titleLarge, t.titleMedium, t.titleSmall).forEachIndexed { i, stil ->
                val stufe = i + 1
                wahl(stringResource(R.string.heading_level, stufe), stil.copy(fontWeight = FontWeight.Bold)) { v, b ->
                    absatzformSetzen(v, b, Absatzform.Ueberschrift(stufe.toUInt()))
                }
            }
            HorizontalDivider()
            wahl(stringResource(R.string.text_small), t.bodySmall) { v, b ->
                absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, FontSize.SMALL)
            }
            wahl(stringResource(R.string.text_normal), t.bodyLarge) { v, b ->
                if (absatzform(v, b) is Absatzform.Ueberschrift) absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, FontSize.NORMAL)
            }
            wahl(stringResource(R.string.text_large), t.titleLarge.copy(fontWeight = FontWeight.Normal)) { v, b ->
                absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, FontSize.LARGE)
            }
        }
    }
}

@Composable
private fun Ausrichtungswahl(
    jetzt: TextAlign,
    setzen: (TextAlign) -> Unit,
) {
    var offen by remember { mutableStateOf(false) }
    val reihe =
        listOf(
            TextAlign.LEFT to R.string.align_left,
            TextAlign.CENTER to R.string.align_center,
            TextAlign.RIGHT to R.string.align_right,
        )
    Box {
        val symbol = Symbole.ausrichtung(reihe.indexOfFirst { it.first == jetzt })
        Knopf(symbol, stringResource(R.string.alignment), jetzt != TextAlign.LEFT) { offen = true }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            reihe.forEachIndexed { i, (wo, name) ->
                DropdownMenuItem(
                    text = { Text(stringResource(name)) },
                    leadingIcon = { Icon(Symbole.ausrichtung(i), contentDescription = null) },
                    onClick = {
                        offen = false
                        setzen(wo)
                    },
                )
            }
        }
    }
}

/**
 * Link setzen oder ändern. Steht die Marke in einem Link, gilt er ganz;
 * sonst die Auswahl. Ohne Auswahl wird der Text eingefügt. Ob das Ziel eines
 * sein darf, sagt der Kern (kein `javascript:`). As on the desktop the address
 * comes filled in where the selection names one, or without a selection the
 * clipboard; it is selected, so whoever wants another just types it.
 */
@Composable
private fun Verweisdialog(
    feld: Formatfeld,
    editor: Schreibeditor,
    schliessen: () -> Unit,
) {
    val context = LocalContext.current
    val entwurf = remember(feld) { Verweisentwurf(feld, editor.suggestLink) { copiedText(context) } }
    val focus = remember { FocusRequester() }
    AlertDialog(
        onDismissRequest = schliessen,
        title = {
            Text(stringResource(if (entwurf.vorhanden != null) R.string.edit_link else R.string.insert_link))
        },
        text = {
            // In here: outside, the dialog's fields do not exist yet.
            if (entwurf.suggested) LaunchedEffect(entwurf) { focus.requestFocus() }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!entwurf.mehrzeilig) {
                    OutlinedTextField(
                        value = entwurf.anzeige,
                        onValueChange = { entwurf.anzeige = it },
                        label = { Text(stringResource(R.string.text)) },
                        singleLine = true,
                    )
                }
                OutlinedTextField(
                    value = entwurf.adresse,
                    onValueChange = {
                        entwurf.adresse = it
                        entwurf.fehler = null
                    },
                    label = { Text(stringResource(R.string.link_address_or_email)) },
                    singleLine = true,
                    isError = entwurf.fehler != null,
                    modifier = Modifier.focusRequester(focus),
                    supportingText = entwurf.fehler?.let { { Text(stringResource(it)) } },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { if (entwurf.uebernehmen(editor.verweisPruefen)) schliessen() }) {
                Text(stringResource(R.string.apply))
            }
        },
        dismissButton = {
            Row {
                if (entwurf.vorhanden != null) {
                    TextButton(onClick = {
                        entwurf.entfernen()
                        schliessen()
                    }) { Text(stringResource(R.string.remove)) }
                }
                TextButton(onClick = schliessen) { Text(stringResource(R.string.cancel)) }
            }
        },
    )
}

/** Was im Link-Dialog steht, und was „Übernehmen“ daraus macht. */
private class Verweisentwurf(
    private val feld: Formatfeld,
    suggestLink: (String) -> String?,
    copied: () -> String?,
) {
    private val auswahl = feld.auswahl

    /** Der Link an der Marke, wenn sie in einem steht: Bereich und Ziel. */
    val vorhanden = if (auswahl.collapsed) feld.formtext.verweisBei(auswahl.min) else null
    private val bereich = vorhanden?.first ?: (auswahl.min until auswahl.max)
    private val alterText = feld.formtext.text.substring(bereich.first, bereich.last + 1)

    /** Über Absätze hinweg wird nur verlinkt, der Text bleibt. */
    val mehrzeilig = alterText.contains('\n')
    var anzeige by mutableStateOf(alterText.replace(ZEILENUMBRUCH, ' '))
    private val suggestion =
        if (vorhanden != null) null else (if (auswahl.collapsed) copied() else alterText)?.let(suggestLink)
    val suggested = suggestion != null
    var adresse by mutableStateOf(
        (vorhanden?.second ?: suggestion).orEmpty().let {
            TextFieldValue(it, if (suggested) TextRange(0, it.length) else TextRange(it.length))
        },
    )
    var fehler by mutableStateOf<Int?>(null)

    /** Setzt den Link, wenn das Ziel eines sein darf; sonst steht der Grund (ein Text der App) in [fehler]. */
    fun uebernehmen(verweisPruefen: (String) -> String?): Boolean {
        val ziel = verweisPruefen(adresse.text)
        if (ziel == null) {
            fehler = R.string.not_a_link_address
        } else {
            val von = bereich.first
            val bis = bereich.last + 1
            val text = anzeige.trim().ifEmpty { adresse.text.trim().removePrefix("mailto:") }
            feld.aendern { _, _ ->
                if (mehrzeilig || (text == alterText && bis > von)) {
                    verweisSetzen(von, bis, ziel)
                    bis
                } else {
                    verweisEinfuegen(von, bis, text, ziel)
                }
            }
        }
        return ziel != null
    }

    fun entfernen() = feld.aendern { _, _ -> verweisSetzen(bereich.first, bereich.last + 1, null).let { null } }
}

/** What was copied last, as text. Android shows the person that it was read. */
private fun copiedText(context: Context): String? =
    context
        .getSystemService(ClipboardManager::class.java)
        ?.primaryClip
        ?.takeIf { it.itemCount > 0 }
        ?.getItemAt(0)
        ?.text
        ?.toString()
