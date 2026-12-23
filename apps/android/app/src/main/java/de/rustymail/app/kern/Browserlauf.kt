package de.rustymail.app.kern

import de.rustymail.core.BrowserLogin
import de.rustymail.core.LoginResult
import de.rustymail.core.LoopbackListener
import de.rustymail.core.Provider
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration.Companion.seconds

/**
 * Wo der Browser nach der Anmeldung wieder ankommt: ein Lauscher des Kerns
 * auf diesem Gerät (`http://localhost:<port>`). In den Tests eine Attrappe.
 */
interface Lauscher {
    fun umleitung(anbieter: Provider): String

    /** Die Adresse, mit der der Browser zurückkam. */
    suspend fun warten(anmeldung: BrowserLogin): String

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
    private val rueckweg: LoopbackListener,
    private val io: CoroutineDispatcher,
) : Lauscher {
    override fun umleitung(anbieter: Provider): String = rueckweg.redirect(anbieter)

    override suspend fun warten(anmeldung: BrowserLogin): String = withContext(io) { rueckweg.wait(anmeldung) }

    override fun schliessen() {
        rueckweg.cancel()
        rueckweg.close()
    }

    companion object {
        /** Bindet einen freien Port — blockierend, daher auf [io]. */
        suspend fun oeffnen(
            zurueck: String,
            io: CoroutineDispatcher,
        ): Lauscher = withContext(io) { RustLauscher(LoopbackListener.open(zurueck), io) }
    }
}

/**
 * „Mit Google/Microsoft anmelden" und „Neu anmelden": Lauscher aufstellen,
 * Anmeldeseite öffnen lassen, auf die Rückkehr warten, dem Kern übergeben.
 *
 * Abgeschlossen wird, sobald der Lauscher den Code hat und die App vorn ist
 * ([vorn]) — springt der Browser nicht zurück, nach einer Frist trotzdem.
 * Wird die Coroutine abgebrochen (Abbrechen, Bildschirm zu), endet das
 * Warten, und der Port ist wieder frei.
 */
class Browserlauf(
    private val quelle: KernQuelle,
    private val lauscher: suspend () -> Lauscher,
    private val vorn: suspend () -> Unit = {},
    /** Hält die App wach, solange der Browser offen ist; gibt eine Freigabe zurück. */
    private val wachHalten: () -> () -> Unit = { {} },
) {
    suspend fun anmelden(
        anbieter: Provider,
        kontoId: String?,
        oeffnen: (String) -> Unit,
    ): LoginResult {
        val kern = quelle.kern()
        val rueckweg = lauscher()
        var freigeben: () -> Unit = {}
        try {
            val beginn = kern.beginLogin(anbieter, rueckweg.umleitung(anbieter), kontoId)
            freigeben = wachHalten()
            oeffnen(beginn.address)
            val rueckkehr = rueckweg.warten(beginn)
            // Ab Android 15 hat eine App im Hintergrund nach Sekunden kein Netz
            // mehr, und hinter dem Custom Tab liegt sie im Hintergrund. Der
            // Tausch des Codes wartet deshalb, bis die Rückkehr sie nach vorn
            // geholt hat — höchstens [VORN_FRIST], dann versucht er es so.
            withTimeoutOrNull(VORN_FRIST) { vorn() }
            return kern.finishLogin(rueckkehr)
        } finally {
            freigeben()
            rueckweg.schliessen()
        }
    }

    private companion object {
        val VORN_FRIST = 30.seconds
    }
}
