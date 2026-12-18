package de.rustymail.app

import android.content.Intent
import androidx.core.net.toUri
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = android.app.Application::class)
class RueckkehrTest {
    @Test
    fun die_adresse_aus_dem_browser_fuehrt_zur_rueckkehr_activity() {
        val kontext = RuntimeEnvironment.getApplication()
        val absicht =
            Intent(Intent.ACTION_VIEW, "${kontext.packageName}://anmeldung".toUri())
                .addCategory(Intent.CATEGORY_BROWSABLE)
        val ziel = kontext.packageManager.resolveActivity(absicht, 0)
        assertEquals(RueckkehrActivity::class.java.name, ziel?.activityInfo?.name)
    }

    @Test
    fun die_rueckkehr_holt_die_app_nach_vorn_und_schliesst_den_tab() {
        val rueckkehr = Robolectric.buildActivity(RueckkehrActivity::class.java).create().get()
        val weiter = shadowOf(rueckkehr).nextStartedActivity
        assertEquals(MainActivity::class.java.name, weiter.component?.className)
        assertTrue(weiter.flags and Intent.FLAG_ACTIVITY_CLEAR_TOP != 0)
        assertTrue(weiter.flags and Intent.FLAG_ACTIVITY_SINGLE_TOP != 0)
        assertTrue(rueckkehr.isFinishing)
    }
}
