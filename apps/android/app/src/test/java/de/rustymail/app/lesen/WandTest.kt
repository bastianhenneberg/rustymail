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

    /** Wie unter iOS: Nur Web und Mail verlassen die App; alles andere bleibt ungeöffnet, ohne Rückfrage. */
    @Test
    fun links_mit_fremdem_schema_gehen_nicht_an_die_rueckfrage() {
        val fremde =
            listOf(
                "intent://scan/#Intent;scheme=zxing;package=com.example;end",
                "file:///sdcard/Download/x.html",
                "content://com.android.contacts/contacts",
                "javascript:alert(1)",
                "tel:+491234",
                "market://details?id=com.example",
                "data:text/html,x",
            )
        for (adresse in fremde) assertTrue(adresse, wand.shouldOverrideUrlLoading(null, anfrage(adresse)))
        assertEquals(emptyList<String>(), geoeffnet)
        for (adresse in listOf("http://example.org/", "HTTPS://example.org/a", "mailto:a@example.org")) {
            assertTrue(wand.shouldOverrideUrlLoading(null, anfrage(adresse)))
        }
        assertEquals(listOf("http://example.org/", "HTTPS://example.org/a", "mailto:a@example.org"), geoeffnet)
    }

    @Test
    fun das_dokument_kommt_nur_als_hauptseite_unter_der_basis_mit_csp_im_kopf() {
        // Vor dem Setzen: auch die Basis abgelehnt.
        assertEquals(403, wand.shouldInterceptRequest(null, anfrage(Abschottung.BASIS, hauptseite = true)).statusCode)
        wand.dokument = Abschottung.dokument("<p>Hallo</p><script>x()</script>", fremdeErlaubt = false)
        val seite = wand.shouldInterceptRequest(null, anfrage(Abschottung.BASIS, hauptseite = true))
        assertEquals(200, seite.statusCode)
        assertEquals("text/html", seite.mimeType)
        val csp = seite.responseHeaders["Content-Security-Policy"].orEmpty()
        assertTrue(
            csp,
            csp.contains("script-src 'none'") && csp.contains("img-src data: https://cid.rustymail.invalid;"),
        )
        assertTrue(
            seite.data
                .readBytes()
                .toString(Charsets.UTF_8)
                .contains("<p>Hallo</p>"),
        )
        // Dieselbe Adresse als Bild oder Rahmen, und data: als Hauptseite: abgelehnt.
        assertEquals(403, wand.shouldInterceptRequest(null, anfrage(Abschottung.BASIS)).statusCode)
        assertEquals(403, wand.shouldInterceptRequest(null, anfrage("data:text/html,x", hauptseite = true)).statusCode)
        assertEquals(
            403,
            wand.shouldInterceptRequest(null, anfrage("https://example.org/", hauptseite = true)).statusCode,
        )
    }

    companion object {
        fun anfrage(
            adresse: String,
            hauptseite: Boolean = false,
        ) = object : WebResourceRequest {
            override fun getUrl(): Uri = Uri.parse(adresse)

            override fun isForMainFrame() = hauptseite

            override fun isRedirect() = false

            override fun hasGesture() = false

            override fun getMethod() = "GET"

            override fun getRequestHeaders() = emptyMap<String, String>()
        }
    }
}
