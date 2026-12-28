package de.rustymail.app.lesen

import android.view.ContextThemeWrapper
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.viewinterop.AndroidView
import de.rustymail.app.ui.LocalMailFont
import de.rustymail.app.ui.web
import java.io.ByteArrayInputStream

/**
 * Die WebView: ohne Skript, ohne Datei- und Inhaltszugriff, ohne eigenes
 * Netz. Was sie anfragt, beantwortet [Wand]. [dunkel] nur für eine Mail mit
 * eigener dunkler Fassung ([Abschottung.hasDarkVersion]); jede andere bleibt hell.
 *
 * Gibt der Rahmen keine Höhe vor (in der Leseansicht), ist das Blatt so hoch
 * wie die Mail: Gerollt wird das Gespräch, nicht das Blatt.
 */
@Composable
internal fun Mailblatt(
    dokument: Abschottung.Antwort,
    dunkel: Boolean,
    anfrage: (String) -> Abschottung.Antwort,
    modifier: Modifier = Modifier,
    verweis: (String) -> Unit,
) = Blatt(dokument, dunkel, rollt = true, modifier) { Wand(anfrage, verweis = verweis) }

/**
 * Wie [Mailblatt], mit eigener [wand]: Sie erfährt, wann die Mail steht und ob
 * der Zeichenprozess starb. Ein Blatt, das so hoch ist wie die Mail, [rollt]
 * nicht selbst: Nach dem Vergrössern bliebe es sonst verschoben stehen, oben
 * abgeschnitten und unten leer.
 */
@Composable
internal fun Blatt(
    dokument: Abschottung.Antwort,
    dunkel: Boolean,
    rollt: Boolean,
    modifier: Modifier,
    wand: () -> Wand,
) {
    val font = LocalMailFont.current.web
    AndroidView(
        factory = { kontext ->
            // Die WebView liest hell/dunkel aus dem Thema ihres Kontexts, nicht aus Compose.
            val thema =
                if (dunkel) {
                    android.R.style.Theme_Material_NoActionBar
                } else {
                    android.R.style.Theme_Material_Light_NoActionBar
                }
            WebView(ContextThemeWrapper(kontext, thema)).apply {
                // Nur mit WRAP_CONTENT misst die WebView ihre Höhe am Inhalt.
                layoutParams =
                    ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                with(settings) {
                    javaScriptEnabled = false
                    allowFileAccess = false
                    allowContentAccess = false
                    blockNetworkLoads = true
                    // Bleibt zu: `http`-Bilder gehen über die Basisadresse an die Wand (Abschottung.BASIS).
                    mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
                    javaScriptCanOpenWindowsAutomatically = false
                    setSupportMultipleWindows(false)
                    setGeolocationEnabled(false)
                    useWideViewPort = true
                    loadWithOverviewMode = true
                    builtInZoomControls = true
                    displayZoomControls = false
                    // For mails that name no font, as chosen in the settings.
                    standardFontFamily = font
                }
                if (!rollt) {
                    setOnScrollChangeListener { blatt, quer, hoch, _, _ -> if (hoch != 0) blatt.scrollTo(quer, 0) }
                }
                webViewClient = wand()
            }
        },
        update = { blatt ->
            // Nur neu laden, wenn sich das Dokument geändert hat (Zustimmung zu Bildern).
            val bisher = blatt.webViewClient as Wand
            if (bisher.dokument !== dokument) {
                bisher.dokument = dokument
                blatt.loadUrl(Abschottung.BASIS)
            }
        },
        onRelease = WebView::destroy,
        // Die WebView malt sonst über ihre Grenzen: Ein hohes Blatt verdeckte den Kopf der Nachricht.
        modifier = modifier.nurImBild().clipToBounds(),
    )
}

/**
 * Liegt das Blatt ganz ausserhalb des Bildes, wird es nicht gezeichnet. Beim
 * Wechsel zu einem anderen Bildschirm malt Android das Gespräch in eine
 * Zwischenebene; eine WebView ohne sichtbare Fläche bringt dabei die App zum
 * Absturz (`GLFunctorDrawable`, Android 16). Unter zugeklappten Nachrichten
 * liegt ein Blatt leicht knapp unter dem Rand.
 */
@Composable
private fun Modifier.nurImBild(): Modifier {
    var imBild by remember { mutableStateOf(true) }
    return onGloballyPositioned { imBild = !it.boundsInWindow().isEmpty }
        .drawWithContent { if (imBild) drawContent() }
}

/**
 * Beantwortet jede Anfrage selbst — nie `null`, denn das hiesse „lade selbst".
 * Links öffnet nicht die WebView, sondern die Rückfrage der App — und die
 * bekommt nur Web und Mail ([Abschottung.oeffenbar]).
 */
internal class Wand(
    private val anfrage: (String) -> Abschottung.Antwort,
    /** Die Mail steht. */
    private val fertig: () -> Unit = {},
    /** There is something to see; images may still be missing. */
    private val visible: () -> Unit = {},
    /** Der Zeichenprozess ist gestorben: Dieses Blatt zeichnet nie wieder. */
    private val abgestuerzt: () -> Unit = {},
    private val verweis: (String) -> Unit,
) : WebViewClient() {
    /** Was unter [Abschottung.BASIS] als Hauptseite kommt. Gesetzt vom Hauptthread, gelesen im Netzfaden. */
    @Volatile var dokument: Abschottung.Antwort? = null

    override fun shouldInterceptRequest(
        view: WebView?,
        request: WebResourceRequest,
    ): WebResourceResponse {
        val adresse = request.url.toString()
        val antwort =
            if (request.isForMainFrame && adresse == Abschottung.BASIS) {
                dokument ?: Abschottung.Antwort.ABGELEHNT
            } else {
                anfrage(adresse)
            }
        return antwort.alsAntwort()
    }

    private fun Abschottung.Antwort.alsAntwort(): WebResourceResponse {
        val kopf = mutableMapOf("Cache-Control" to "no-store")
        richtlinie?.let { kopf["Content-Security-Policy"] = it }
        return WebResourceResponse(
            medientyp,
            if (medientyp == "text/html") "UTF-8" else null,
            status,
            if (status == Abschottung.OK) "OK" else "Forbidden",
            kopf,
            ByteArrayInputStream(inhalt),
        )
    }

    override fun shouldOverrideUrlLoading(
        view: WebView?,
        request: WebResourceRequest,
    ): Boolean {
        val ziel = request.url.toString()
        if (Abschottung.oeffenbar(ziel)) verweis(ziel)
        return true
    }

    override fun onPageFinished(
        view: WebView?,
        url: String?,
    ) = fertig()

    override fun onPageCommitVisible(
        view: WebView?,
        url: String?,
    ) = visible()

    /** Stirbt der Zeichenprozess, bleibt die App; die Leseansicht baut ein neues Blatt. */
    override fun onRenderProcessGone(
        view: WebView?,
        detail: RenderProcessGoneDetail?,
    ): Boolean {
        abgestuerzt()
        return true
    }
}
