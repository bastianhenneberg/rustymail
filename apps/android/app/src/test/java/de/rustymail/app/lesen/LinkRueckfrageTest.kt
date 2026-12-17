package de.rustymail.app.lesen

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Die Rückfrage vor einem Link: Sie öffnet nur Web und Mail, wie unter iOS. */
@RunWith(RobolectricTestRunner::class)
class LinkRueckfrageTest {
    @get:Rule val compose = createComposeRule()

    private val geoeffnet = mutableListOf<String>()
    private val oeffner =
        object : UriHandler {
            override fun openUri(uri: String) {
                geoeffnet += uri
            }
        }

    private fun zeigen(ziel: String) {
        compose.setContent {
            var offen by remember { mutableStateOf(true) }
            CompositionLocalProvider(LocalUriHandler provides oeffner) {
                if (offen) LinkRueckfrage(ziel) { offen = false }
            }
        }
    }

    @Test
    fun ein_weblink_wird_nach_rueckfrage_geoeffnet() {
        zeigen("https://example.org/")
        compose.onNodeWithText("Öffnen").performClick()
        assertEquals(listOf("https://example.org/"), geoeffnet)
    }

    @Test
    fun ein_intent_link_wird_weder_angeboten_noch_geoeffnet() {
        zeigen("intent://scan/#Intent;scheme=zxing;end")
        compose.onAllNodesWithText("Öffnen").assertCountEquals(0)
        compose.onAllNodesWithText("Link öffnen?").assertCountEquals(0)
        assertEquals(emptyList<String>(), geoeffnet)
    }
}
