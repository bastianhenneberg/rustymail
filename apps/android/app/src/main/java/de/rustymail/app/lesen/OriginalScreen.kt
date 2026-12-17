package de.rustymail.app.lesen

import android.view.ContextThemeWrapper
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.io.ByteArrayInputStream

/** Was die Originalansicht tun kann. */
interface OriginalAktionen {
    fun zurueck()

    fun fremdeLaden()

    fun meldungGezeigt()

    /** Für die WebView, auf ihrem Lade-Thread. */
    fun anfrage(adresse: String): Abschottung.Antwort
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OriginalScreen(
    betreff: String,
    zustand: OriginalZustand,
    aktionen: OriginalAktionen,
) {
    val leiste = remember { SnackbarHostState() }
    var verweis: String? by remember { mutableStateOf(null) }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.showSnackbar(meldung)
            aktionen.meldungGezeigt()
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(betreff, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    IconButton(onClick = aktionen::zurueck) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Zurück")
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(leiste) },
    ) { innen ->
        Column(Modifier.padding(innen).fillMaxSize()) {
            if (zustand.hatFremdes && !zustand.fremdeErlaubt) FremdeBilder(aktionen::fremdeLaden)
            val html = zustand.html
            if (html == null) {
                LinearProgressIndicator(Modifier.fillMaxWidth())
            } else {
                val dunkel = MaterialTheme.colorScheme.surface.luminance() < HALB
                val erlaubt = zustand.fremdeErlaubt
                val dokument = remember(html, erlaubt) { Abschottung.dokument(html, erlaubt) }
                Mailblatt(
                    dokument,
                    dunkel,
                    aktionen::anfrage,
                    Modifier.fillMaxSize(),
                ) { verweis = it }
            }
        }
    }
    verweis?.let { LinkRueckfrage(it) { verweis = null } }
}

/** Fremde Bilder verraten dem Absender, dass und wann die Mail offen war: erst fragen. */
@Composable
private fun FremdeBilder(laden: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Column(
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                "Bilder von fremden Servern sind nicht geladen. Wer sie lädt, verrät dem Absender, " +
                    "dass und wann die Mail geöffnet wurde.",
                style = MaterialTheme.typography.bodyMedium,
            )
            TextButton(onClick = laden) { Text("Bilder laden") }
        }
    }
}

/**
 * Die WebView: ohne Skript, ohne Datei- und Inhaltszugriff, ohne eigenes
 * Netz. Was sie anfragt, beantwortet [Wand]. Das Blatt bleibt hell, ausser
 * die Mail bringt selbst eine dunkle Fassung mit (`prefers-color-scheme`) —
 * wie auf dem Desktop.
 */
@Composable
internal fun Mailblatt(
    dokument: Abschottung.Antwort,
    dunkel: Boolean,
    anfrage: (String) -> Abschottung.Antwort,
    modifier: Modifier = Modifier,
    verweis: (String) -> Unit,
) {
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
                with(settings) {
                    javaScriptEnabled = false
                    allowFileAccess = false
                    allowContentAccess = false
                    blockNetworkLoads = true
                    javaScriptCanOpenWindowsAutomatically = false
                    setSupportMultipleWindows(false)
                    setGeolocationEnabled(false)
                    useWideViewPort = true
                    loadWithOverviewMode = true
                    builtInZoomControls = true
                    displayZoomControls = false
                }
                webViewClient = Wand(anfrage) { ziel -> post { verweis(ziel) } }
            }
        },
        update = { blatt ->
            // Nur neu laden, wenn sich das Dokument geändert hat (Zustimmung zu Bildern).
            val wand = blatt.webViewClient as Wand
            if (wand.dokument !== dokument) {
                wand.dokument = dokument
                blatt.loadUrl(Abschottung.BASIS)
            }
        },
        modifier = modifier,
    )
}

/**
 * Beantwortet jede Anfrage selbst — nie `null`, denn das hiesse „lade selbst".
 * Links öffnet nicht die WebView, sondern die Rückfrage der App — und die
 * bekommt nur Web und Mail ([Abschottung.oeffenbar]).
 */
internal class Wand(
    private val anfrage: (String) -> Abschottung.Antwort,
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

    /** Stirbt der Zeichenprozess, bleibt die App: Die Ansicht ist dann leer, nicht der Absturz. */
    override fun onRenderProcessGone(
        view: WebView?,
        detail: RenderProcessGoneDetail?,
    ): Boolean = true
}

private const val HALB = 0.5f
