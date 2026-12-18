package de.rustymail.app.kern

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class AnmeldeDienstTest {
    @Test
    fun der_dienst_laeuft_im_vordergrund_mit_einer_meldung() {
        val dienst =
            Robolectric
                .buildService(AnmeldeDienst::class.java)
                .create()
                .startCommand(0, 1)
                .get()
        val meldung = shadowOf(dienst).lastForegroundNotification
        assertNotNull("ohne Vordergrund friert Android die App hinter dem Browser ein", meldung)
        assertEquals("Anmeldung im Browser läuft", meldung.extras.getString("android.title"))
    }

    @Test
    fun wach_halten_startet_den_dienst_und_die_freigabe_beendet_ihn() {
        val app = RuntimeEnvironment.getApplication()
        val freigeben = AnmeldeDienst.wachHalten(app)
        assertEquals(AnmeldeDienst::class.java.name, shadowOf(app).nextStartedService.component?.className)
        freigeben()
        assertEquals(AnmeldeDienst::class.java.name, shadowOf(app).nextStoppedService.component?.className)
    }
}
