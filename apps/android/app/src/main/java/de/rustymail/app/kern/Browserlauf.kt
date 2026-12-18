package de.rustymail.app.kern

import de.rustymail.kern.Anbieter
import de.rustymail.kern.Angemeldet
import de.rustymail.kern.Browseranmeldung
import de.rustymail.kern.Rueckweg
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/**
 * Wo der Browser nach der Anmeldung wieder ankommt: ein Lauscher des Kerns
 * auf diesem Gerät (`http://localhost:<port>`). In den Tests eine Attrappe.
 */
interface Lauscher {
    fun umleitung(anbieter: Anbieter): String

    /** Die Adresse, mit der der Browser zurückkam. */
    suspend fun warten(anmeldung: Browseranmeldung): String

    /** Beendet ein laufendes [warten] und gibt den Port frei. */
    fun schliessen()
}

/**
 * Der Lauscher aus dem Kern. [zurueck] ist die Adresse der App, auf die der
 * Browser danach weitergeleitet wird ([RueckkehrActivity][de.rustymail.app.RueckkehrActivity]);
 * den Code trägt sie nicht, den hat dann schon der Lauscher.
 *
 * Wie beim [HintergrundKern]: `warten` treibt UniFFI auf dem Thread des
 * Rufers, also auf [io].
 */
class RustLauscher private constructor(
    private val rueckweg: Rueckweg,
    private val io: CoroutineDispatcher,
) : Lauscher {
    override fun umleitung(anbieter: Anbieter): String = rueckweg.umleitung(anbieter)

    override suspend fun warten(anmeldung: Browseranmeldung): String = withContext(io) { rueckweg.warten(anmeldung) }

    override fun schliessen() {
        rueckweg.abbrechen()
        rueckweg.close()
    }

    companion object {
        /** Bindet einen freien Port — blockierend, daher auf [io]. */
        suspend fun oeffnen(
            zurueck: String,
            io: CoroutineDispatcher,
        ): Lauscher = withContext(io) { RustLauscher(Rueckweg.oeffnen(zurueck), io) }
    }
}

/**
 * „Mit Google/Microsoft anmelden" und „Neu anmelden": Lauscher aufstellen,
 * Anmeldeseite öffnen lassen, auf die Rückkehr warten, dem Kern übergeben.
 *
 * Abgeschlossen wird, sobald der Lauscher den Code hat — auch wenn der
 * Browser danach nicht in die App zurückspringt. Wird die Coroutine
 * abgebrochen (Abbrechen, Bildschirm zu), endet das Warten, und der Port ist
 * wieder frei.
 */
class Browserlauf(
    private val quelle: KernQuelle,
    private val lauscher: suspend () -> Lauscher,
) {
    suspend fun anmelden(
        anbieter: Anbieter,
        kontoId: String?,
        oeffnen: (String) -> Unit,
    ): Angemeldet {
        val kern = quelle.kern()
        val rueckweg = lauscher()
        try {
            val beginn = kern.anmeldungBeginnen(anbieter, rueckweg.umleitung(anbieter), kontoId)
            oeffnen(beginn.adresse)
            return kern.anmeldungAbschliessen(rueckweg.warten(beginn))
        } finally {
            rueckweg.schliessen()
        }
    }
}
