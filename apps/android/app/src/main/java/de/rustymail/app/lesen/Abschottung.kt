package de.rustymail.app.lesen

import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder

/**
 * Was die WebView der Originalansicht laden darf — als reine Logik, ohne
 * WebView, damit es sich ohne Gerät prüfen lässt.
 *
 * Die Regel: **Die WebView geht nie selbst ins Netz.** Jede Anfrage
 * beantwortet [antworten]: Inline-Bilder (`cid:`) aus der Nachricht, fremde
 * Bilder nur nach Zustimmung und dann über den Kern (derselbe TLS-Weg wie
 * der Mailabruf), alles andere mit einer leeren 403. Ein `null` gäbe es
 * nicht — das hiesse für die WebView „lade selbst".
 *
 * Dazu, doppelt genäht: eine Content-Security-Policy im Dokument, kein
 * JavaScript, kein Datei- und Inhaltszugriff, Netzladen gesperrt.
 */
object Abschottung {
    /** Als Name: Die Fassungen mit `Charset` gibt es erst ab Android 13. */
    private const val UTF8 = "UTF-8"

    /** Unter dieser Adresse liegt das Dokument; sie wird nie aufgelöst. */
    const val BASIS = "https://original.rustymail.invalid/"

    /** Inline-Bilder: `cid:x` wird zu `https://cid.rustymail.invalid/x`, damit die WebView danach fragt. */
    const val CID_HOST = "cid.rustymail.invalid"

    private val CID = Regex("""(?i)\bcid:([^"'\s)>]+)""")
    private val FREMD =
        Regex(
            """(?i)(?:\b(?:src|background|poster)\s*=\s*["']?\s*""" +
                """|url\(\s*["']?\s*|\bsrcset\s*=\s*["']?[^"']*?)https?://""",
        )
    private val KOPF = Regex("""(?i)<head\b[^>]*>""")
    private val HTML = Regex("""(?i)<html\b[^>]*>""")
    private val DOCTYPE = Regex("""(?i)^\s*<!doctype[^>]*>""")

    /** Ob das HTML Bilder oder Hintergründe von fremden Servern lädt. */
    fun hatFremdes(html: String): Boolean = FREMD.containsMatchIn(html)

    /**
     * Das bereinigte HTML des Kerns, fertig für die WebView: Inline-Bilder
     * umgeschrieben, eine CSP im Kopf. Ohne Zustimmung lässt die CSP nur
     * Inline-Bilder und `data:` zu.
     */
    fun vorbereiten(
        html: String,
        fremdeErlaubt: Boolean,
    ): String {
        val meta =
            """<meta http-equiv="Content-Security-Policy" content="${richtlinie(fremdeErlaubt)}">""" +
                """<meta name="viewport" content="width=device-width, initial-scale=1">"""
        val umgeschrieben =
            CID.replace(html) { treffer ->
                "https://$CID_HOST/" + URLEncoder.encode(treffer.groupValues[1], UTF8)
            }
        // Die CSP gilt nur im <head>; ausserhalb verwirft die WebView sie.
        val kopf = KOPF.find(umgeschrieben)
        val davor = kopf ?: HTML.find(umgeschrieben) ?: DOCTYPE.find(umgeschrieben)
        val einschub = if (kopf != null) meta else "<head>$meta</head>"
        val stelle = davor?.range?.last?.plus(1) ?: 0
        return umgeschrieben.replaceRange(stelle, stelle, einschub)
    }

    /** Ohne Zustimmung nur Inline-Bilder und `data:`; Skript, Schriften, Formulare nie. */
    fun richtlinie(fremdeErlaubt: Boolean): String {
        val bilder = if (fremdeErlaubt) "https: http: data: https://$CID_HOST" else "data: https://$CID_HOST"
        return "default-src 'none'; img-src $bilder; style-src 'unsafe-inline'; " +
            "font-src 'none'; script-src 'none'; form-action 'none'; base-uri 'none'"
    }

    /**
     * Das Dokument selbst. Die WebView lädt [BASIS], und die Wand antwortet
     * darauf — und nur als Hauptseite — hiermit, die CSP auch als Kopfzeile.
     * `loadDataWithBaseURL` ging nicht: Die WebView fragt dafür eine
     * `data:`-Adresse an, und die lehnt die Wand ab wie alles Unbekannte.
     */
    fun dokument(
        html: String,
        fremdeErlaubt: Boolean,
    ) = Antwort(
        OK,
        "text/html",
        vorbereiten(html, fremdeErlaubt).toByteArray(Charsets.UTF_8),
        richtlinie(fremdeErlaubt),
    )

    const val OK = 200
    private const val VERBOTEN = 403

    /** Was auf eine Anfrage zurückgeht. [inhalt] leer und [status] 403: abgelehnt. */
    class Antwort(
        val status: Int,
        val medientyp: String,
        val inhalt: ByteArray,
        /** Die CSP als Kopfzeile, beim Dokument. */
        val richtlinie: String? = null,
    ) {
        companion object {
            val ABGELEHNT = Antwort(VERBOTEN, "text/plain", ByteArray(0))
        }
    }

    /**
     * Beantwortet JEDE Anfrage der WebView. [inline] und [fremd] holen beim
     * Kern; `null` von dort heisst: gibt es nicht, also abgelehnt.
     */
    fun antworten(
        adresse: String,
        fremdeErlaubt: Boolean,
        inline: (contentId: String) -> Bild?,
        fremd: (adresse: String) -> Bild?,
    ): Antwort {
        val uri =
            try {
                URI(adresse)
            } catch (_: java.net.URISyntaxException) {
                return Antwort.ABGELEHNT
            }
        val schema = uri.scheme?.lowercase()
        val bild =
            when {
                schema == "https" && uri.host == CID_HOST -> {
                    val kennung = URLDecoder.decode(uri.rawPath.removePrefix("/"), UTF8)
                    inline(kennung)
                }

                (schema == "https" || schema == "http") && fremdeErlaubt && uri.host?.endsWith(".invalid") == false -> {
                    fremd(adresse)
                }

                else -> {
                    null
                }
            }
        // Nur Bilder: Was der Kern sonst liefert, ist hier nicht gefragt.
        return bild?.takeIf { it.medientyp.startsWith("image/") }?.let { Antwort(OK, it.medientyp, it.inhalt) }
            ?: Antwort.ABGELEHNT
    }

    /** Ein Bild, wie der Kern es liefert. */
    class Bild(
        val medientyp: String,
        val inhalt: ByteArray,
    )
}
