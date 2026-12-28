package de.rustymail.app.lesen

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

    /**
     * Unter dieser Adresse liegt das Dokument; sie wird nie aufgelöst. Mit
     * Absicht `http`: Unter `https` verwirft die WebView jedes `http`-Bild als
     * gemischten Inhalt, ohne die Wand zu fragen — es lud dann auch nach der
     * Zustimmung nie (#1934). So fragt sie, und das Bild holt der Kern. Über
     * das Netz geht dabei nichts. Selbst laden dürfte die WebView `http` ohnehin
     * nicht: Android sperrt es der App, ausser zu Sperrlisten für Zertifikate.
     */
    const val BASIS = "http://original.rustymail.invalid/"

    /** Inline-Bilder: `cid:x` wird zu `https://cid.rustymail.invalid/x`, damit die WebView danach fragt. */
    const val CID_HOST = "cid.rustymail.invalid"

    private val CID = Regex("""(?i)\bcid:([^"'\s)>]+)""")
    private val FREMD =
        Regex(
            """(?i)(?:\b(?:src|background|poster)\s*=\s*["']?\s*""" +
                """|url\(\s*["']?\s*|\bsrcset\s*=\s*["']?[^"']*?)https?://""",
        )

    /**
     * Ein Doctype ganz vorn. Davor nur, was der HTML-Parser als Leerraum
     * überliest — `\s` kennte auch den vertikalen Tab, und der ist Text:
     * Danach zählte der Doctype nicht mehr, und unser `<head>` stünde im
     * `<body>`. Der Doctype endet am ersten `>`, auch in Anführungszeichen.
     */
    private val DOCTYPE = Regex("""^[\t\n\u000C\r ]*<!doctype[^>]*>""", RegexOption.IGNORE_CASE)

    /**
     * Steht vor den Stilen der Mail, verliert also gegen jede eigene Angabe.
     * Lange Codezeilen und Adressen brechen um: Sonst richtet sich die Breite
     * des Blatts nach ihnen, und die ganze Mail würde winzig.
     */
    private const val GRUNDSTIL = "pre{white-space:pre-wrap}body{overflow-wrap:break-word}"

    /** A dark version of the mail's own: colours for the dark, not only the word `color-scheme`. */
    private val DARK_VERSION = Regex("""prefers-color-scheme\s*:\s*dark|light-dark\(""", RegexOption.IGNORE_CASE)

    /** Was die App bei einem angetippten Link überhaupt öffnet — wie unter iOS. */
    private val OEFFENBAR = setOf("http", "https", "mailto")

    /** Ob das HTML Bilder oder Hintergründe von fremden Servern lädt. */
    fun hatFremdes(html: String): Boolean = FREMD.containsMatchIn(html)

    /**
     * Whether the mail brings its own dark version — the same rule as on iOS.
     * `color-scheme` alone only announces one: The WebView then draws a black
     * page under the dark text the mail names itself (#2031).
     */
    fun hasDarkVersion(html: String): Boolean = DARK_VERSION.containsMatchIn(html)

    /**
     * Ob ein angetippter Link die App verlassen darf: nur Web und Mail.
     * `intent:`, `file:`, `content:` und alles andere öffnet die App nicht —
     * auch nicht nach Rückfrage.
     */
    fun oeffenbar(ziel: String): Boolean = ziel.substringBefore(':', "").lowercase() in OEFFENBAR

    /**
     * Das bereinigte HTML des Kerns, fertig für die WebView: Inline-Bilder
     * umgeschrieben, eine CSP im Kopf. Ohne Zustimmung lässt die CSP nur
     * Inline-Bilder und `data:` zu.
     *
     * Das `viewport` nennt keine Vergrösserung: Nur dann passt die WebView eine
     * Mail mit fester Breite ein (`loadWithOverviewMode`). Mit
     * `initial-scale=1` schnitte sie sie rechts ab.
     *
     * Der Kopf mit der CSP steht vor allem, was aus der Mail kommt (nur ihr
     * Doctype bleibt davor, sonst fiele sie in den Quirks-Modus). Ihn im
     * HTML der Mail zu suchen, ginge nicht: Bei `<head title=">">` landete
     * die CSP im Attributwert, und dort gilt sie nicht. Der `<head>` der Mail
     * kommt danach in den Modus „nach dem Kopf"; ihre `<style>` und `<title>`
     * hängt der Parser trotzdem in den echten Kopf, die Darstellung bleibt.
     */
    fun vorbereiten(
        html: String,
        fremdeErlaubt: Boolean,
    ): String {
        val meta =
            """<meta http-equiv="Content-Security-Policy" content="${richtlinie(fremdeErlaubt)}">""" +
                """<meta name="viewport" content="width=device-width">""" +
                "<style>$GRUNDSTIL</style>"
        val umgeschrieben =
            CID.replace(html) { treffer ->
                "https://$CID_HOST/" + URLEncoder.encode(treffer.groupValues[1], UTF8)
            }
        // Die CSP gilt nur im <head>; ausserhalb verwirft die WebView sie.
        val stelle =
            DOCTYPE
                .find(umgeschrieben)
                ?.range
                ?.last
                ?.plus(1) ?: 0
        return umgeschrieben.replaceRange(stelle, stelle, "<head>$meta</head>")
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

    /**
     * Scheme, host and path of what the WebView asks for. Not `java.net.URI`:
     * It refuses `|` in a query and knows no host with an underscore, and mails
     * have both. The WebView has normalised the address
     * already, the core checks it again before it fetches.
     */
    private val ADDRESS = Regex("""^(?i)(https?)://(?:[^/?#@]*@)?([^/?#@:]+)(?::\d*)?(?:/([^?#]*))?(?:[?#].*)?$""")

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
        val (schema, host, rawPath) =
            ADDRESS.find(adresse)?.destructured ?: return Antwort.ABGELEHNT
        val secure = schema.equals("https", ignoreCase = true)
        val bild =
            when {
                secure && host == CID_HOST -> {
                    val kennung = URLDecoder.decode(rawPath, UTF8)
                    inline(kennung)
                }

                fremdeErlaubt && !host.endsWith(".invalid", ignoreCase = true) -> {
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
