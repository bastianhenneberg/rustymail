package de.rustymail.app.kern

import android.app.Application
import android.net.ConnectivityManager
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowNetwork

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class NetworkReturnTest {
    private val connectivity = RuntimeEnvironment.getApplication().getSystemService(ConnectivityManager::class.java)
    private var returns = 0
    private val networkReturn = NetworkReturn(connectivity) { returns++ }

    private val callback get() = shadowOf(connectivity).networkCallbacks.single()

    @Test
    fun the_network_there_from_the_start_is_no_return() {
        networkReturn.start()
        callback.onAvailable(checkNotNull(connectivity.activeNetwork))
        assertEquals(0, returns)
    }

    @Test
    fun a_network_after_a_gap_and_another_network_are_one() {
        networkReturn.start()
        val same = checkNotNull(connectivity.activeNetwork)
        callback.onLost(same)
        callback.onAvailable(same)
        assertEquals("after a gap", 1, returns)
        callback.onAvailable(ShadowNetwork.newInstance(4711))
        assertEquals("from Wi-Fi to mobile", 2, returns)
    }

    @Test
    fun in_the_background_nobody_listens() {
        networkReturn.start()
        networkReturn.stop()
        assertEquals(0, shadowOf(connectivity).networkCallbacks.size)
        networkReturn.start()
        assertEquals(1, shadowOf(connectivity).networkCallbacks.size)
    }
}
