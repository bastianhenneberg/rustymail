package de.rustymail.app.einrichten

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.kern.Browserlauf
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountChange
import de.rustymail.core.AccountSettings
import de.rustymail.core.AuthMethod
import de.rustymail.core.ConnectionSettings
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Health
import de.rustymail.core.MailProtocol
import de.rustymail.core.NewAccount
import de.rustymail.core.Provider
import de.rustymail.core.TlsMode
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
    val protokoll: MailProtocol = MailProtocol.IMAP,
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
    /** What the new account is for (#12062). For both ways, password and browser. */
    val area: AccountArea = AccountArea.PRIVATE,
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Angelegt: Die Oberfläche geht zum Postfach. */
    val fertig: Boolean = false,
    /** Die Anmeldung im Browser läuft bei diesem Anbieter. */
    val imBrowser: Provider? = null,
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
    private val browserlauf: Browserlauf?,
    private val texts: Texts,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(EinrichtenZustand())
    val zustand: StateFlow<EinrichtenZustand> = zustandFluss.asStateFlow()
    private var imBrowser: Job? = null

    /**
     * „Mit Google“ / „Mit Microsoft“: Anmeldung im Browser. Gab es das Konto
     * schon, erneuert der Kern nur dessen Zugriff — so kommt ein Konto
     * zurück, dessen Anmeldung abgelaufen ist.
     */
    fun mitAnbieter(anbieter: Provider) {
        val lauf = browserlauf ?: return
        if (imBrowser?.isActive == true) return
        zustandFluss.update { it.copy(imBrowser = anbieter, anbieterMeldung = null) }
        imBrowser =
            viewModelScope.launch {
                try {
                    val result =
                        lauf.anmelden(anbieter, kontoId = null) { adresse ->
                            zustandFluss.update { it.copy(browserOeffnen = adresse, anmeldeseite = adresse) }
                        }
                    // An account that was there already keeps its area: this was only a new login.
                    if (result.new) keepArea(quelle.kern(), result.accountId)
                    // Auch wenn das Postfach gerade nicht antwortet: Das Konto
                    // steht, und das Postfach sagt selbst, was los ist.
                    zustandFluss.update { it.copy(fertig = true) }
                } catch (fehler: CoreException) {
                    zustandFluss.update { it.copy(anbieterMeldung = texts.coreError(fehler)) }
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

    fun chooseArea(area: AccountArea) = zustandFluss.update { it.copy(area = area) }

    /** The core creates every account as private; only another choice is written. */
    private suspend fun keepArea(
        core: CoreInterface,
        accountId: String,
    ) {
        val area = zustandFluss.value.area
        if (area != AccountArea.PRIVATE) core.setAccountArea(accountId, area)
    }

    fun anlegen() {
        val entwurf =
            try {
                entwurf(texts, zustandFluss.value.formular)
            } catch (fehler: CoreException.InvalidInput) {
                zustandFluss.update { it.copy(meldung = fehler.reason) }
                return
            }
        zustandFluss.update { it.copy(laeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                when (val befund = kern.checkDraft(entwurf, null)) {
                    is Health.Broken -> {
                        abbrechen(befund.reason)
                    }

                    is Health.LoginRequired -> {
                        abbrechen(befund.reason)
                    }

                    else -> {
                        keepArea(kern, kern.createAccount(entwurf))
                        zustandFluss.update { it.copy(laeuft = false, fertig = true) }
                    }
                }
            } catch (fehler: CoreException) {
                abbrechen(texts.coreError(fehler))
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
        if (neu.isEmpty()) "" else "$vorsilbe.$neu" // i18n: keep — a host name, not text
    } else {
        feld
    }
    val jmap = nachher.protokoll == MailProtocol.JMAP
    return nachher.copy(
        imapHost = if (jmap) nachher.imapHost else mitziehen(nachher.imapHost, "imap"),
        smtpHost = mitziehen(nachher.smtpHost, "smtp"),
    )
}

private fun domain(adresse: String): String = adresse.substringAfter('@', "").trim()

/** Das Formular als Entwurf für den Kern, oder [Fehler.Eingabe] mit dem Grund. */
internal fun entwurf(
    texts: Texts,
    formular: Kontoformular,
): NewAccount {
    mangel(texts, formular, passwortNoetig = true)?.let { throw CoreException.InvalidInput(it) }
    val adresse = formular.adresse.trim()
    return NewAccount(
        label = adresse,
        address = adresse,
        senderName = formular.absendername.trim().ifEmpty { null },
        protocol = formular.protokoll,
        connection = verbindung(texts, formular, AuthMethod.PASSWORD),
        secret = formular.passwort,
    )
}

/**
 * Die Änderung an einem bestehenden Konto. Ein leeres Passwort lässt das
 * gespeicherte stehen; die Anmeldeart bleibt die des Kontos (eine Browser-
 * Anmeldung wird nicht still zum Passwort).
 */
internal fun aenderung(
    texts: Texts,
    formular: Kontoformular,
    beschriftung: String,
    anmeldeart: AuthMethod,
): AccountChange {
    mangel(texts, formular, passwortNoetig = false)?.let { throw CoreException.InvalidInput(it) }
    return AccountChange(
        label = beschriftung.trim(),
        address = formular.adresse.trim(),
        senderName = formular.absendername.trim().ifEmpty { null },
        protocol = formular.protokoll,
        connection = verbindung(texts, formular, anmeldeart),
        secret = formular.passwort.ifEmpty { null },
    )
}

/** Das Formular aus den Einstellungen eines Kontos — ohne Passwort, das bleibt im Tresor. */
internal fun formular(einstellungen: AccountSettings): Kontoformular =
    with(einstellungen.connection) {
        Kontoformular(
            protokoll = einstellungen.protocol,
            adresse = einstellungen.address,
            absendername = einstellungen.senderName.orEmpty(),
            benutzer = username.takeUnless { it == einstellungen.address }.orEmpty(),
            imapHost = host,
            imapPort = port.toString(),
            starttls = tlsMode == TlsMode.STARTTLS,
            smtpHost = smtpHost.orEmpty(),
            smtpPort = (smtpPort ?: SMTPS_PORT.toUShort()).toString(),
        )
    }

private fun verbindung(
    texts: Texts,
    formular: Kontoformular,
    anmeldeart: AuthMethod,
): ConnectionSettings {
    val jmap = formular.protokoll == MailProtocol.JMAP
    val port = port(texts, formular.imapPort, texts.get(if (jmap) R.string.server else R.string.incoming))
    return ConnectionSettings(
        host = formular.imapHost.trim(),
        port = port,
        username = formular.benutzer.trim().ifEmpty { formular.adresse.trim() },
        tlsMode = if (!jmap && formular.starttls) TlsMode.STARTTLS else TlsMode.TLS,
        jmapSession = null,
        authMethod = anmeldeart,
        provider = null,
        // JMAP sendet über HTTP: Ein SMTP-Feld würde nur mitgespeichert, nie benutzt.
        smtpHost = if (jmap) null else formular.smtpHost.trim().ifEmpty { null },
        smtpPort = if (jmap) null else port(texts, formular.smtpPort, texts.get(R.string.outgoing)),
    )
}

/** Was fehlt, damit es ein Entwurf wird — `null`, wenn nichts. */
private fun mangel(
    texts: Texts,
    formular: Kontoformular,
    passwortNoetig: Boolean,
): String? =
    when {
        !formular.adresse.contains('@') -> texts.get(R.string.address_needs_at)
        passwortNoetig && formular.passwort.isEmpty() -> texts.get(R.string.needs_password)
        formular.imapHost.isBlank() -> texts.get(R.string.needs_server)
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
    protokoll: MailProtocol,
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
            protokoll == MailProtocol.JMAP && formular.imapHost == vorbelegt -> ""
            protokoll == MailProtocol.IMAP && formular.imapHost.isBlank() -> vorbelegt
            else -> formular.imapHost
        }
    return formular.copy(protokoll = protokoll, imapPort = port, imapHost = server)
}

private fun vorgabeport(protokoll: MailProtocol): Int = if (protokoll == MailProtocol.JMAP) JMAP_PORT else IMAPS_PORT

private const val JMAP_PORT = 443
private const val IMAPS_PORT = 993
private const val SMTPS_PORT = 465

private fun port(
    texts: Texts,
    text: String,
    wofuer: String,
): UShort =
    text
        .trim()
        .toIntOrNull()
        ?.takeIf { it in 1..UShort.MAX_VALUE.toInt() }
        ?.toUShort()
        ?: throw CoreException.InvalidInput(texts.get(R.string.port_not_a_number, wofuer))
