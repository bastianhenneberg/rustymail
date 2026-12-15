package de.rustymail.app.einrichten

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Fehler
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.Kontoentwurf
import de.rustymail.kern.Protokoll
import de.rustymail.kern.Verbindungsdaten
import de.rustymail.kern.Verschluesselung
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Was im Formular steht. Ports als Text, so wie getippt. */
data class Kontoformular(
    val adresse: String = "",
    val absendername: String = "",
    val passwort: String = "",
    val benutzer: String = "",
    val imapHost: String = "",
    val imapPort: String = "993",
    val smtpHost: String = "",
    val smtpPort: String = "465",
)

data class EinrichtenZustand(
    val formular: Kontoformular = Kontoformular(),
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Angelegt: Die Oberfläche geht zum Postfach. */
    val fertig: Boolean = false,
)

/**
 * Ein IMAP-Konto mit Passwort einrichten: erst prüfen (anmelden, ohne etwas
 * zu speichern), dann anlegen. Das Passwort geht einmal an den Kern und liegt
 * danach nur im Tresor.
 */
class EinrichtenViewModel(
    private val quelle: KernQuelle,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(EinrichtenZustand())
    val zustand: StateFlow<EinrichtenZustand> = zustandFluss.asStateFlow()

    fun aendern(aenderung: (Kontoformular) -> Kontoformular) =
        zustandFluss.update { it.copy(formular = vorbelegen(it.formular, aenderung(it.formular)), meldung = null) }

    fun anlegen() {
        val entwurf =
            try {
                entwurf(zustandFluss.value.formular)
            } catch (fehler: Fehler.Eingabe) {
                zustandFluss.update { it.copy(meldung = fehler.grund) }
                return
            }
        zustandFluss.update { it.copy(laeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                when (val befund = kern.entwurfPruefen(entwurf, null)) {
                    is Gesundheit.Kaputt -> {
                        abbrechen(befund.grund)
                    }

                    is Gesundheit.AnmeldungNoetig -> {
                        abbrechen(befund.grund)
                    }

                    else -> {
                        kern.kontoAnlegen(entwurf)
                        zustandFluss.update { it.copy(laeuft = false, fertig = true) }
                    }
                }
            } catch (fehler: Fehler) {
                abbrechen(fehler.alsMeldung())
            }
        }
    }

    private fun abbrechen(grund: String) = zustandFluss.update { it.copy(laeuft = false, meldung = grund) }
}

/**
 * Was sich aus der Adresse ergibt, solange niemand es selbst eingetragen hat:
 * Server `imap.<domain>` und `smtp.<domain>`. Der Benutzername bleibt leer und
 * gilt dann als die Adresse.
 */
internal fun vorbelegen(
    vorher: Kontoformular,
    nachher: Kontoformular,
): Kontoformular {
    if (vorher.adresse == nachher.adresse) return nachher
    val alt = domain(vorher.adresse)
    val neu = domain(nachher.adresse)

    // Nur was von hier stammt, zieht mit: leer oder genau die alte Vorbelegung.
    fun mitziehen(
        feld: String,
        vorsilbe: String,
    ) = if (feld.isEmpty() || (alt.isNotEmpty() && feld == "$vorsilbe.$alt")) {
        if (neu.isEmpty()) "" else "$vorsilbe.$neu"
    } else {
        feld
    }
    return nachher.copy(imapHost = mitziehen(nachher.imapHost, "imap"), smtpHost = mitziehen(nachher.smtpHost, "smtp"))
}

private fun domain(adresse: String): String = adresse.substringAfter('@', "").trim()

/** Das Formular als Entwurf für den Kern, oder [Fehler.Eingabe] mit dem Grund. */
internal fun entwurf(formular: Kontoformular): Kontoentwurf {
    mangel(formular)?.let { throw Fehler.Eingabe(it) }
    val adresse = formular.adresse.trim()
    val imapPort = port(formular.imapPort, "Posteingang")
    val smtpPort = port(formular.smtpPort, "Postausgang")
    val name = formular.absendername.trim().ifEmpty { null }
    return Kontoentwurf(
        beschriftung = adresse,
        adresse = adresse,
        absendername = name,
        protokoll = Protokoll.IMAP,
        verbindung =
            Verbindungsdaten(
                host = formular.imapHost.trim(),
                port = imapPort,
                benutzer = formular.benutzer.trim().ifEmpty { adresse },
                verschluesselung = verschluesselung(imapPort),
                jmapSitzung = null,
                anmeldeart = Anmeldeart.PASSWORT,
                anbieter = null,
                smtpHost = formular.smtpHost.trim().ifEmpty { null },
                smtpPort = smtpPort,
            ),
        geheimnis = formular.passwort,
    )
}

/** Was fehlt, damit es ein Entwurf wird — `null`, wenn nichts. */
private fun mangel(formular: Kontoformular): String? =
    when {
        !formular.adresse.contains('@') -> "Die Adresse braucht ein @."
        formular.passwort.isEmpty() -> "Ohne Passwort geht es nicht."
        formular.imapHost.isBlank() -> "Ohne Posteingangsserver geht es nicht."
        else -> null
    }

/**
 * 143 ist Klartext mit STARTTLS, alles andere implizites TLS — wie auf dem
 * Desktop. Einen Rückfall auf Klartext gibt es nicht.
 */
private fun verschluesselung(port: UShort): Verschluesselung =
    if (port.toInt() == STARTTLS_PORT) Verschluesselung.STARTTLS else Verschluesselung.TLS

private const val STARTTLS_PORT = 143

private fun port(
    text: String,
    wofuer: String,
): UShort =
    text
        .trim()
        .toIntOrNull()
        ?.takeIf { it in 1..UShort.MAX_VALUE.toInt() }
        ?.toUShort()
        ?: throw Fehler.Eingabe("Der Port für den $wofuer ist keine Zahl zwischen 1 und 65535.")
