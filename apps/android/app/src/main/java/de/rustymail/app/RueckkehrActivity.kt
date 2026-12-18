package de.rustymail.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Die Rückkehr aus der Browser-Anmeldung: Der Lauscher des Kerns leitet den
 * Browser auf `<applicationId>://anmeldung` weiter, und diese Activity holt
 * die App nach vorn. `CLEAR_TOP` schließt dabei den Custom Tab, der über der
 * [MainActivity] liegt; `SINGLE_TOP` behält deren Zustand (die laufende
 * Anmeldung im ViewModel).
 *
 * Sie trägt nichts weiter: Den Code hat zu dem Zeitpunkt schon der Lauscher.
 * Ruft eine fremde Seite diese Adresse auf, kommt nur die App nach vorn.
 */
class RueckkehrActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startActivity(
            Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
        finish()
    }
}
