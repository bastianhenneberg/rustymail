package de.rustymail.app.schreiben

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class SchreibenZustand(
    /** `null`, solange Vorlage oder Entwurf noch kommen. */
    val inhalt: Entwurfsinhalt? = null,
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Ein früherer Versand brach ab; die Person entscheidet (Zeitpunkt in ms). */
    val versandUnklarSeit: Long? = null,
    /** Gesendet oder verworfen: Die Oberfläche geht zurück. */
    val fertig: Boolean = false,
    /** Nach dem Senden: was die Oberfläche kurz sagt. */
    val ergebnis: String? = null,
    /** Ein gespeicherter Entwurf, der weitergeschrieben wird. */
    val fortgesetzt: Boolean = false,
    /**
     * Die HTML-Signatur des Kontos, für die Vorschau unter dem Text. Ob sie
     * mitgeht, sagt [Entwurfsinhalt.mitSignatur]. Eine Klartext-Signatur
     * steht im Text und braucht das nicht.
     */
    val signatur: Signatur? = null,
)

/**
 * Schreiben, Antworten, Weiterleiten — immer über einen Entwurf: Er wird
 * nach jeder Pause im Tippen auf dem Gerät gesichert, und gesendet wird der
 * gesicherte Stand. Stirbt die App dabei, ist die Mail noch da.
 *
 * [nachher] überlebt den Bildschirm: Dort läuft das letzte Sichern, wenn die
 * Person die Maske verlässt.
 */
class SchreibenViewModel(
    private val quelle: KernQuelle,
    auftrag: Schreibauftrag,
    private val nachher: CoroutineScope,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(SchreibenZustand())
    val zustand: StateFlow<SchreibenZustand> = zustandFluss.asStateFlow()

    private var entwurfId: String? = null
    private var stand = 0L
    private var gesichert: Entwurfsinhalt? = null
    private var sichernPlan: Job? = null
    private val sichernSperre = Mutex()

    init {
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                when (auftrag) {
                    is Schreibauftrag.Vorlage -> {
                        val vorlage = kern.schreibvorlage(auftrag.kontoId, auftrag.art, auftrag.bezugNachrichtId)
                        entwurfId = vorlage.entwurfId
                        val zitat = vorlage.zitat?.let { zitatEinleiten(vorlage.art, it) }
                        zustandFluss.update {
                            it.copy(
                                inhalt =
                                    Entwurfsinhalt(
                                        kontoId = vorlage.kontoId,
                                        art = vorlage.art,
                                        bezugNachrichtId = vorlage.bezugNachrichtId,
                                        an = adressfeld(vorlage.an),
                                        kopie = adressfeld(vorlage.kopie),
                                        blindkopie = "",
                                        betreff = vorlage.betreff,
                                        text = vorbelegung(vorlage.signatur, zitat),
                                        mitSignatur = vorlage.htmlSignatur,
                                        // Android schreibt noch Klartext (#11452: Editor folgt).
                                        dokument = null,
                                    ),
                            )
                        }
                        if (vorlage.htmlSignatur) signaturLaden(kern, vorlage.kontoId)
                    }

                    is Schreibauftrag.Entwurf -> {
                        val entwurf = kern.entwurfOeffnen(auftrag.ordnerId, auftrag.schluessel)
                        entwurfId = entwurf.id
                        stand = entwurf.stand
                        gesichert = entwurf.inhalt
                        zustandFluss.update {
                            it.copy(
                                inhalt = entwurf.inhalt,
                                versandUnklarSeit = entwurf.versandUnklarSeit,
                                fortgesetzt = true,
                            )
                        }
                        signaturLaden(kern, entwurf.inhalt.kontoId)
                    }
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    /** Ohne Signatur bleibt die Maske benutzbar: Die Vorschau fehlt dann, mehr nicht. */
    private suspend fun signaturLaden(
        kern: KernInterface,
        kontoId: String,
    ) {
        val signatur =
            try {
                kern.signatur(kontoId)
            } catch (_: Fehler) {
                return
            }
        if (signatur.art == Signaturart.HTML && signatur.html != null) {
            zustandFluss.update { it.copy(signatur = signatur) }
        }
    }

    fun aendern(aenderung: (Entwurfsinhalt) -> Entwurfsinhalt) {
        val inhalt = zustandFluss.value.inhalt ?: return
        var neu = aenderung(inhalt)
        // Ein formatierter Entwurf (vom Desktop) gilt mit seinem Dokument.
        // Wer hier den Text ändert, schreibt Klartext weiter: Sonst gewönne
        // beim Speichern das alte Dokument gegen die Änderung.
        if (neu.text != inhalt.text) neu = neu.copy(dokument = null)
        zustandFluss.update { it.copy(inhalt = neu, meldung = null) }
        sichernPlan?.cancel()
        sichernPlan =
            viewModelScope.launch {
                delay(PAUSE_MS)
                sichernOderMelden()
            }
    }

    fun senden() {
        val jetzt = zustandFluss.value
        val inhalt = jetzt.inhalt?.takeUnless { jetzt.laeuft } ?: return
        // Eine Weiterleitung trägt die alte Nachricht und darf ohne eigenen Text gehen.
        if (inhalt.art != Schreibart.WEITERLEITEN && ohneEigenenText(inhalt.art, inhalt.text)) {
            zustandFluss.update { it.copy(meldung = "Die Nachricht ist leer.") }
            return
        }
        sichernPlan?.cancel()
        zustandFluss.update { it.copy(laeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                // Gesendet wird, was gesichert ist — also erst sichern.
                sichern(auchLeer = true)
                quelle.kern().entwurfSenden(entwurfId ?: return@launch)
                zustandFluss.update { it.copy(laeuft = false, fertig = true, ergebnis = "Gesendet.") }
            } catch (fehler: Fehler.VersandUnklar) {
                zustandFluss.update { it.copy(laeuft = false, versandUnklarSeit = fehler.seit) }
            } catch (fehler: Fehler) {
                // Die Maske bleibt offen: Wer sie bei einer Ablehnung schliesst,
                // verliert den Text.
                zustandFluss.update { it.copy(laeuft = false, meldung = fehler.alsMeldung()) }
            }
        }
    }

    /** Die Antwort auf „Ob die Mail rausging, ist unklar". */
    fun versandKlaeren(gesendet: Boolean) {
        val id = entwurfId ?: return
        zustandFluss.update { it.copy(versandUnklarSeit = null) }
        viewModelScope.launch {
            try {
                quelle.kern().entwurfVersandKlaeren(id, gesendet)
                if (gesendet) {
                    zustandFluss.update { it.copy(fertig = true, ergebnis = "Als gesendet behandelt.") }
                } else {
                    senden()
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    fun verwerfen() {
        sichernPlan?.cancel()
        val id = entwurfId
        viewModelScope.launch {
            try {
                // Einen Entwurf, den es noch nicht gibt, gibt es auch nicht zu verwerfen.
                if (id != null && gesichert != null) {
                    quelle.kern().entwurfVerwerfen(id)
                    val kontoId = zustandFluss.value.inhalt?.kontoId
                    if (kontoId != null) zumServer(kontoId)
                }
                zustandFluss.update { it.copy(fertig = true, ergebnis = "Verworfen.") }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    /**
     * Nimmt die Serverkopie eines verworfenen Entwurfs gleich weg, wie der
     * Desktop — sonst läge sie bis zum nächsten Abgleich noch in „Entwürfe“.
     */
    private fun zumServer(kontoId: String) {
        nachher.launch {
            try {
                quelle.kern().entwuerfeAbgleichen(kontoId)
            } catch (_: Fehler) {
                // Ohne Netz: Der nächste Abgleich nimmt es mit.
            }
        }
    }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    /** Die Maske geht zu, ohne Senden oder Verwerfen: das Letzte noch sichern. */
    override fun onCleared() {
        if (!zustandFluss.value.fertig) nachher.launch { sichernOderMelden() }
    }

    private suspend fun sichernOderMelden() {
        try {
            sichern()
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(meldung = "Nicht gesichert: ${fehler.alsMeldung()}") }
        }
    }

    /**
     * Sichert den Stand, wenn er sich geändert hat. Eine Maske, in der noch
     * niemand etwas geschrieben hat, ist kein Entwurf — ausser vor dem Senden.
     */
    private suspend fun sichern(auchLeer: Boolean = false) {
        sichernSperre.withLock {
            val inhalt = zustandFluss.value.inhalt
            val id = entwurfId
            if (inhalt == null || id == null || !lohnt(inhalt, auchLeer)) return
            stand += 1
            quelle.kern().entwurfSpeichern(id, stand, inhalt)
            gesichert = inhalt
        }
    }

    /**
     * Ob [inhalt] gesichert werden muss: geändert und nicht unberührt leer.
     * Wie auf dem Desktop zählt jedes Kopffeld, auch ein Betreff allein; die
     * Signatur allein zählt nicht.
     */
    private fun lohnt(
        inhalt: Entwurfsinhalt,
        auchLeer: Boolean,
    ): Boolean {
        val unberuehrt = gesichert == null && ohneInhalt(inhalt)
        return inhalt != gesichert && (auchLeer || !unberuehrt)
    }

    private companion object {
        const val PAUSE_MS = 800L
    }
}
