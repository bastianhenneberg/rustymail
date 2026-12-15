package de.rustymail.app.lesen

import android.net.Uri
import android.webkit.WebResourceRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Der echte WebViewClient der Originalansicht: Er lässt die WebView nie selbst laden. */
@RunWith(RobolectricTestRunner::class)
class WandTest {
    private val geoeffnet = mutableListOf<String>()
    private val wand =
        Wand(
            anfrage = { Abschottung.antworten(it, fremdeErlaubt = false, inline = { null }, fremd = { null }) },
            verweis = { geoeffnet += it },
        )

    private fun anfrage(adresse: String) =
        object : WebResourceRequest {
            override fun getUrl(): Uri = Uri.parse(adresse)

            override fun isForMainFrame() = false

            override fun isRedirect() = false

            override fun hasGesture() = false

            override fun getMethod() = "GET"

            override fun getRequestHeaders() = emptyMap<String, String>()
        }

    @Test
    fun jede_anfrage_bekommt_eine_antwort_unbekanntes_eine_leere_403() {
        for (adresse in listOf("https://example.org/x.png", "file:///etc/hosts", "content://a/b", "data:,x")) {
            // Der Typ ist nicht-null; geprüft wird, dass es eine Ablehnung ist, kein Durchreichen.
            val antwort = wand.shouldInterceptRequest(null, anfrage(adresse))
            assertEquals(adresse, 403, antwort.statusCode)
            assertEquals(adresse, -1, antwort.data.read())
        }
    }

    @Test
    fun links_oeffnet_die_app_nach_rueckfrage_nicht_die_webview() {
        assertTrue(wand.shouldOverrideUrlLoading(null, anfrage("https://example.org/")))
        assertEquals(listOf("https://example.org/"), geoeffnet)
    }
}
