package de.rustymail.app.einrichten

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.Browserlauf
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Anbieter
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Fehler
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.Kontoaenderung
import de.rustymail.kern.Kontoeinstellungen
import de.rustymail.kern.Kontoentwurf
import de.rustymail.kern.Protokoll
import de.rustymail.kern.Verbindungsdaten
import de.rustymail.kern.Verschluesselung
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * Was im Formular steht. Ports als Text, so wie getippt. Bei JMAP ist
 * [imapHost] der Server und [imapPort] sein Port; SMTP gibt es dort nicht.
 */
data class Kontoformular(
    val protokoll: Protokoll = Protokoll.IMAP,
    val adresse: String = "",
    val absendername: String = "",
    val passwort: String = "",
    val benutzer: String = "",
    val imapHost: String = "",
    val imapPort: String = "993",
    /** Beim Lesen STARTTLS statt TLS (nur IMAP). */
    val starttls: Boolean = false,
    val smtpHost: String = "",
    val smtpPort: String = "465",
)

data class EinrichtenZustand(
    val formular: Kontoformular = Kontoformular(),
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Angelegt: Die Oberfläche geht zum Postfach. */
    val fertig: Boolean = false,
    /** Die Anmeldung im Browser läuft bei diesem Anbieter. */
    val imBrowser: Anbieter? = null,
    /**
     * Diese Anmeldeseite soll die Oberfläche öffnen (Custom Tab). Sie meldet
     * mit [EinrichtenViewModel.browserGeoeffnet] zurück; die Adresse bleibt
     * für „Noch einmal öffnen“ in [anmeldeseite].
     */
    val browserOeffnen: String? = null,
    val anmeldeseite: String? = null,
    /**
     * Was bei der Anmeldung im Browser schiefging. Eigenes Feld, weil es unter
     * den Anbieter-Knöpfen steht: [meldung] steht beim Passwort-Formular, nach
     * der Rückkehr aus dem Browser weit außer Sicht (so im Emulator gesehen).
     */
    val anbieterMeldung: String? = null,
)

/**
 * Ein IMAP-Konto mit Passwort einrichten: erst prüfen (anmelden, ohne etwas
 * zu speichern), dann anlegen. Das Passwort geht einmal an den Kern und liegt
 * danach nur im Tresor.
 */
class EinrichtenViewModel(
    private val quelle: KernQuelle,
    private val browserlauf: Browserlauf? = null,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(EinrichtenZustand())
    val zustand: StateFlow<EinrichtenZustand> = zustandFluss.asStateFlow()
    private var imBrowser: Job? = null

    /**
     * „Mit Google“ / „Mit Microsoft“: Anmeldung im Browser. Gab es das Konto
     * schon, erneuert der Kern nur dessen Zugriff — so kommt ein Konto
     * zurück, dessen Anmeldung abgelaufen ist.
     */
    fun mitAnbieter(anbieter: Anbieter) {
        val lauf = browserlauf ?: return
        if (imBrowser?.isActive == true) return
        zustandFluss.update { it.copy(imBrowser = anbieter, anbieterMeldung = null) }
        imBrowser =
            viewModelScope.launch {
                try {
                    lauf.anmelden(anbieter, kontoId = null) { adresse ->
                        zustandFluss.update { it.copy(browserOeffnen = adresse, anmeldeseite = adresse) }
                    }
                    // Auch wenn das Postfach gerade nicht antwortet: Das Konto
                    // steht, und das Postfach sagt selbst, was los ist.
                    zustandFluss.update { it.copy(fertig = true) }
                } catch (fehler: Fehler) {
                    zustandFluss.update { it.copy(anbieterMeldung = fehler.alsMeldung()) }
                } finally {
                    zustandFluss.update { it.copy(imBrowser = null, browserOeffnen = null, anmeldeseite = null) }
                }
            }
    }

    fun browserGeoeffnet() = zustandFluss.update { it.copy(browserOeffnen = null) }

    /** Die Anmeldeseite noch einmal — etwa nachdem der Tab weggewischt wurde. */
    fun browserNochEinmal() = zustandFluss.update { it.copy(browserOeffnen = it.anmeldeseite) }

    /** Ließ sich kein Browser öffnen, wartet auch niemand mehr auf ihn. */
    fun browserAbbrechen(grund: String? = null) {
        imBrowser?.cancel()
        grund?.let { text -> zustandFluss.update { it.copy(anbieterMeldung = text) } }
    }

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
 *
 * Bei JMAP gibt es keine Vorbelegung, wie auf dem Desktop: Der JMAP-Server
 * hat keinen üblichen Namen, und `imap.<domain>` wäre dort ein sicher
 * falscher Vorschlag.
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
    val jmap = nachher.protokoll == Protokoll.JMAP
    return nachher.copy(
        imapHost = if (jmap) nachher.imapHost else mitziehen(nachher.imapHost, "imap"),
        smtpHost = mitziehen(nachher.smtpHost, "smtp"),
    )
}

private fun domain(adresse: String): String = adresse.substringAfter('@', "").trim()

/** Das Formular als Entwurf für den Kern, oder [Fehler.Eingabe] mit dem Grund. */
internal fun entwurf(formular: Kontoformular): Kontoentwurf {
    mangel(formular, passwortNoetig = true)?.let { throw Fehler.Eingabe(it) }
    val adresse = formular.adresse.trim()
    return Kontoentwurf(
        beschriftung = adresse,
        adresse = adresse,
        absendername = formular.absendername.trim().ifEmpty { null },
        protokoll = formular.protokoll,
        verbindung = verbindung(formular, Anmeldeart.PASSWORT),
        geheimnis = formular.passwort,
    )
}

/**
 * Die Änderung an einem bestehenden Konto. Ein leeres Passwort lässt das
 * gespeicherte stehen; die Anmeldeart bleibt die des Kontos (eine Browser-
 * Anmeldung wird nicht still zum Passwort).
 */
internal fun aenderung(
    formular: Kontoformular,
    beschriftung: String,
    anmeldeart: Anmeldeart,
): Kontoaenderung {
    mangel(formular, passwortNoetig = false)?.let { throw Fehler.Eingabe(it) }
    return Kontoaenderung(
        beschriftung = beschriftung.trim(),
        adresse = formular.adresse.trim(),
        absendername = formular.absendername.trim().ifEmpty { null },
        protokoll = formular.protokoll,
        verbindung = verbindung(formular, anmeldeart),
        geheimnis = formular.passwort.ifEmpty { null },
    )
}

/** Das Formular aus den Einstellungen eines Kontos — ohne Passwort, das bleibt im Tresor. */
internal fun formular(einstellungen: Kontoeinstellungen): Kontoformular =
    with(einstellungen.verbindung) {
        Kontoformular(
            protokoll = einstellungen.protokoll,
            adresse = einstellungen.adresse,
            absendername = einstellungen.absendername.orEmpty(),
            benutzer = benutzer.takeUnless { it == einstellungen.adresse }.orEmpty(),
            imapHost = host,
            imapPort = port.toString(),
            starttls = verschluesselung == Verschluesselung.STARTTLS,
            smtpHost = smtpHost.orEmpty(),
            smtpPort = (smtpPort ?: SMTPS_PORT.toUShort()).toString(),
        )
    }

private fun verbindung(
    formular: Kontoformular,
    anmeldeart: Anmeldeart,
): Verbindungsdaten {
    val jmap = formular.protokoll == Protokoll.JMAP
    val port = port(formular.imapPort, if (jmap) "Server" else "Posteingang")
    return Verbindungsdaten(
        host = formular.imapHost.trim(),
        port = port,
        benutzer = formular.benutzer.trim().ifEmpty { formular.adresse.trim() },
        verschluesselung = if (!jmap && formular.starttls) Verschluesselung.STARTTLS else Verschluesselung.TLS,
        jmapSitzung = null,
        anmeldeart = anmeldeart,
        anbieter = null,
        // JMAP sendet über HTTP: Ein SMTP-Feld würde nur mitgespeichert, nie benutzt.
        smtpHost = if (jmap) null else formular.smtpHost.trim().ifEmpty { null },
        smtpPort = if (jmap) null else port(formular.smtpPort, "Postausgang"),
    )
}

/** Was fehlt, damit es ein Entwurf wird — `null`, wenn nichts. */
private fun mangel(
    formular: Kontoformular,
    passwortNoetig: Boolean,
): String? =
    when {
        !formular.adresse.contains('@') -> "Die Adresse braucht ein @."
        passwortNoetig && formular.passwort.isEmpty() -> "Ohne Passwort geht es nicht."
        formular.imapHost.isBlank() -> "Ohne Server geht es nicht."
        else -> null
    }

/**
 * Der Wechsel zwischen IMAP und JMAP nimmt den Vorgabeport mit, solange
 * niemand einen eigenen eingetragen hat: 993 und 443, wie auf dem Desktop.
 * Ebenso die Vorbelegung `imap.<domain>`: Sie geht beim Wechsel zu JMAP und
 * kommt beim Wechsel zurück in ein leeres Feld wieder.
 */
internal fun protokollWechseln(
    formular: Kontoformular,
    protokoll: Protokoll,
): Kontoformular {
    val alt = vorgabeport(formular.protokoll).toString()
    val port =
        if (formular.imapPort.isBlank() ||
            formular.imapPort == alt
        ) {
            vorgabeport(protokoll).toString()
        } else {
            formular.imapPort
        }
    val vorbelegt = domain(formular.adresse).let { if (it.isEmpty()) "" else "imap.$it" }
    val server =
        when {
            protokoll == Protokoll.JMAP && formular.imapHost == vorbelegt -> ""
            protokoll == Protokoll.IMAP && formular.imapHost.isBlank() -> vorbelegt
            else -> formular.imapHost
        }
    return formular.copy(protokoll = protokoll, imapPort = port, imapHost = server)
}

private fun vorgabeport(protokoll: Protokoll): Int = if (protokoll == Protokoll.JMAP) JMAP_PORT else IMAPS_PORT

private const val JMAP_PORT = 443
private const val IMAPS_PORT = 993
private const val SMTPS_PORT = 465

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
