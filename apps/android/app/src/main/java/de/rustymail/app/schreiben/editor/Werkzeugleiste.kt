package de.rustymail.app.schreiben.editor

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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.rustymail.app.ui.dateiLesen
import de.rustymail.kern.Ausrichtung
import de.rustymail.kern.Blockart
import de.rustymail.kern.Datei
import de.rustymail.kern.Schriftgroesse

/** Dieselben Farben wie auf dem Desktop. */
private val FARBEN =
    listOf(
        "Schwarz" to "#000000",
        "Grau" to "#666666",
        "Rot" to "#c0392b",
        "Orange" to "#d35400",
        "Grün" to "#27ae60",
        "Blau" to "#2563eb",
        "Lila" to "#8e44ad",
        "Braun" to "#8b5a2b",
    )

/**
 * Die Leiste über der Tastatur: waagrecht zu schieben, wie bei den
 * Mail-Apps der Plattform. Sie wirkt auf das Feld mit dem Fokus und zeigt,
 * was an der Schreibmarke gilt.
 */
@Composable
fun Werkzeugleiste(
    editor: Schreibeditor,
    bildEinfuegen: (Datei) -> Unit,
    modifier: Modifier = Modifier,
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
            uri?.let { dateiLesen(kontext, it) }?.let(bildEinfuegen)
        }
    Surface(modifier.fillMaxWidth(), tonalElevation = 3.dp) {
        Column {
            HorizontalDivider()
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Knopf(Symbole.rueckgaengig, "Rückgängig", an = false, frei = editor.kannZurueck) {
                    editor.rueckgaengig()
                }
                Knopf(Symbole.wiederholen, "Wiederholen", an = false, frei = editor.kannVor) { editor.wiederholen() }
                Trenner()
                Zeichenknoepfe(editor, form)
                Trenner()
                Absatzknoepfe(editor, block)
                Trenner()
                Knopf(Symbole.verweis, "Link", form.verweis != null) { verweisZeigen = true }
                Knopf(Symbole.bild, "Bild einfügen", an = false) {
                    bildWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
                Knopf(Symbole.formatWeg, "Formatierung entfernen", an = false) {
                    editor.anwenden { von, bis -> formatierungEntfernen(von, bis).let { null } }
                }
            }
        }
    }
    if (verweisZeigen && feld != null) {
        Verweisdialog(feld, editor.verweisPruefen) { verweisZeigen = false }
    }
}

/** Was für Zeichen gilt: B, I, U, S und Farbe. */
@Composable
private fun Zeichenknoepfe(
    editor: Schreibeditor,
    form: Zeichenform,
) {
    Buchstabe("B", "Fett", form.fett, TextStyle(fontWeight = FontWeight.Bold)) { editor.merkmal(Merkmal.FETT) }
    Buchstabe("I", "Kursiv", form.kursiv, TextStyle(fontStyle = FontStyle.Italic)) {
        editor.merkmal(Merkmal.KURSIV)
    }
    val unter = TextStyle(textDecoration = TextDecoration.Underline)
    Buchstabe("U", "Unterstrichen", form.unterstrichen, unter) { editor.merkmal(Merkmal.UNTERSTRICHEN) }
    val durch = TextStyle(textDecoration = TextDecoration.LineThrough)
    Buchstabe("S", "Durchgestrichen", form.durchgestrichen, durch) { editor.merkmal(Merkmal.DURCHGESTRICHEN) }
    Farbwahl(form.farbe) { farbe -> editor.anwenden { von, bis -> farbeSetzen(von, bis, farbe).let { null } } }
}

/** Was für Absätze gilt: Art und Größe, Listen, Einzug, Zitat, Ausrichtung. */
@Composable
private fun Absatzknoepfe(
    editor: Schreibeditor,
    block: Blockform,
) {
    Absatzwahl(block, editor)
    Knopf(Symbole.aufzaehlung, "Aufzählung", block.art is Blockart.Aufzaehlung) {
        editor.anwenden { von, bis -> absatzformSetzen(von, bis, Absatzform.Aufzaehlung).let { null } }
    }
    Knopf(Symbole.nummeriert, "Nummerierte Liste", block.art is Blockart.Nummeriert) {
        editor.anwenden { von, bis -> absatzformSetzen(von, bis, Absatzform.Nummeriert).let { null } }
    }
    Knopf(Symbole.ausruecken, "Ausrücken", an = false, frei = block.listenebene != null) {
        editor.anwenden { von, bis -> einruecken(von, bis, -1).let { null } }
    }
    Knopf(Symbole.einruecken, "Einrücken", an = false, frei = block.listenebene != null) {
        editor.anwenden { von, bis -> einruecken(von, bis, 1).let { null } }
    }
    Knopf(Symbole.zitat, "Zitat", block.zitat > 0u) {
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
            DropdownMenuItem(text = { Text("Standard") }, onClick = {
                offen = false
                setzen(null)
            })
            for ((name, wert) in FARBEN) {
                DropdownMenuItem(
                    text = { Text(name) },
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
            art is Blockart.Ueberschrift -> "H${art.stufe}"
            block.groesse == Schriftgroesse.KLEIN -> "Klein"
            block.groesse == Schriftgroesse.GROSS -> "Groß"
            else -> "Text"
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
                wahl("Überschrift $stufe", stil.copy(fontWeight = FontWeight.Bold)) { v, b ->
                    absatzformSetzen(v, b, Absatzform.Ueberschrift(stufe.toUInt()))
                }
            }
            HorizontalDivider()
            wahl("Text klein", t.bodySmall) { v, b ->
                absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, Schriftgroesse.KLEIN)
            }
            wahl("Text normal", t.bodyLarge) { v, b ->
                if (absatzform(v, b) is Absatzform.Ueberschrift) absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, Schriftgroesse.NORMAL)
            }
            wahl("Text groß", t.titleLarge.copy(fontWeight = FontWeight.Normal)) { v, b ->
                absatzformSetzen(v, b, Absatzform.Absatz)
                groesseSetzen(v, b, Schriftgroesse.GROSS)
            }
        }
    }
}

@Composable
private fun Ausrichtungswahl(
    jetzt: Ausrichtung,
    setzen: (Ausrichtung) -> Unit,
) {
    var offen by remember { mutableStateOf(false) }
    val reihe = listOf(Ausrichtung.LINKS to "Links", Ausrichtung.MITTE to "Zentriert", Ausrichtung.RECHTS to "Rechts")
    Box {
        val symbol = Symbole.ausrichtung(reihe.indexOfFirst { it.first == jetzt })
        Knopf(symbol, "Ausrichtung", jetzt != Ausrichtung.LINKS) { offen = true }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            reihe.forEachIndexed { i, (wo, name) ->
                DropdownMenuItem(
                    text = { Text(name) },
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
 * sein darf, sagt der Kern (kein `javascript:`).
 */
@Composable
private fun Verweisdialog(
    feld: Formatfeld,
    verweisPruefen: (String) -> String?,
    schliessen: () -> Unit,
) {
    val entwurf = remember(feld) { Verweisentwurf(feld) }
    AlertDialog(
        onDismissRequest = schliessen,
        title = { Text(if (entwurf.vorhanden != null) "Link bearbeiten" else "Link einfügen") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!entwurf.mehrzeilig) {
                    OutlinedTextField(
                        value = entwurf.anzeige,
                        onValueChange = { entwurf.anzeige = it },
                        label = { Text("Text") },
                        singleLine = true,
                    )
                }
                OutlinedTextField(
                    value = entwurf.adresse,
                    onValueChange = {
                        entwurf.adresse = it
                        entwurf.fehler = null
                    },
                    label = { Text("Adresse oder E-Mail") },
                    singleLine = true,
                    isError = entwurf.fehler != null,
                    supportingText = entwurf.fehler?.let { { Text(it) } },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { if (entwurf.uebernehmen(verweisPruefen)) schliessen() }) { Text("Übernehmen") }
        },
        dismissButton = {
            Row {
                if (entwurf.vorhanden != null) {
                    TextButton(onClick = {
                        entwurf.entfernen()
                        schliessen()
                    }) { Text("Entfernen") }
                }
                TextButton(onClick = schliessen) { Text("Abbrechen") }
            }
        },
    )
}

/** Was im Link-Dialog steht, und was „Übernehmen“ daraus macht. */
private class Verweisentwurf(
    private val feld: Formatfeld,
) {
    private val auswahl = feld.auswahl

    /** Der Link an der Marke, wenn sie in einem steht: Bereich und Ziel. */
    val vorhanden = if (auswahl.collapsed) feld.formtext.verweisBei(auswahl.min) else null
    private val bereich = vorhanden?.first ?: (auswahl.min until auswahl.max)
    private val alterText = feld.formtext.text.substring(bereich.first, bereich.last + 1)

    /** Über Absätze hinweg wird nur verlinkt, der Text bleibt. */
    val mehrzeilig = alterText.contains('\n')
    var anzeige by mutableStateOf(alterText.replace(ZEILENUMBRUCH, ' '))
    var adresse by mutableStateOf(vorhanden?.second.orEmpty())
    var fehler by mutableStateOf<String?>(null)

    /** Setzt den Link, wenn das Ziel eines sein darf; sonst steht der Grund in [fehler]. */
    fun uebernehmen(verweisPruefen: (String) -> String?): Boolean {
        val ziel = verweisPruefen(adresse)
        if (ziel == null) {
            fehler = "Das ist keine Adresse, die ein Link sein kann."
        } else {
            val von = bereich.first
            val bis = bereich.last + 1
            val text = anzeige.trim().ifEmpty { adresse.trim() }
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
