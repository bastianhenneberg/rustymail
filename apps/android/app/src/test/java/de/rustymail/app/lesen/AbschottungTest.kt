package de.rustymail.app.lesen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AbschottungTest {
    private val gefragt = mutableListOf<String>()
    private val png = Abschottung.Bild("image/png", byteArrayOf(1, 2, 3))

    private fun antwort(
        adresse: String,
        erlaubt: Boolean = false,
        inline: Abschottung.Bild? = png,
        fremd: Abschottung.Bild? = png,
    ) = Abschottung.antworten(
        adresse,
        erlaubt,
        inline = {
            gefragt += "cid:$it"
            inline
        },
        fremd = {
            gefragt += it
            fremd
        },
    )

    @Test
    fun alles_unbekannte_bekommt_eine_leere_403_und_fragt_niemanden() {
        val adressen =
            listOf(
                "file:///data/data/de.rustymail.app/files/darstellung",
                "content://com.android.contacts/contacts",
                "javascript:alert(1)",
                "ftp://example.org/x.png",
                "about:blank",
                "intent://scan/#Intent;end",
                "https://original.rustymail.invalid/stil.css",
                "http://original.rustymail.invalid/stil.css",
                "kein uri mit leerzeichen",
            )
        for (adresse in adressen) {
            val antwort = antwort(adresse, erlaubt = true)
            assertEquals(adresse, 403, antwort.status)
            assertEquals(adresse, 0, antwort.inhalt.size)
        }
        assertEquals(emptyList<String>(), gefragt)
    }

    @Test
    fun fremde_bilder_nur_nach_zustimmung() {
        assertEquals(403, antwort("https://tracker.example/pixel.gif").status)
        assertEquals(emptyList<String>(), gefragt)
        assertEquals(200, antwort("https://tracker.example/pixel.gif", erlaubt = true).status)
        assertEquals(listOf("https://tracker.example/pixel.gif"), gefragt)
    }

    /** #12048: Addresses a browser loads and `java.net.URI` refuses. */
    @Test
    fun unusual_image_addresses_reach_the_core() {
        for (address in listOf(
            "https://cdn.example/logo.png?a=1|2",
            "https://cdn.example/logo.png?size[w]=100",
            "https://my_shop.example/logo.png",
            "http://cdn.example:8080",
        )) {
            assertEquals(address, 200, antwort(address, erlaubt = true).status)
            assertEquals(address, 403, antwort(address, erlaubt = false).status)
        }
        for (address in listOf("https://x.example@a.invalid/b", "https://A.INVALID:1/b", "https:///b", "file:///b")) {
            assertEquals(address, 403, antwort(address, erlaubt = true).status)
        }
    }

    @Test
    fun inline_bilder_kommen_aus_der_nachricht_auch_ohne_zustimmung() {
        val html = Abschottung.vorbereiten("""<img src="cid:logo@firma.example">""", fremdeErlaubt = false)
        assertTrue(html, html.contains("https://cid.rustymail.invalid/logo%40firma.example"))
        val antwort = antwort("https://cid.rustymail.invalid/logo%40firma.example")
        assertEquals(200, antwort.status)
        assertEquals("image/png", antwort.medientyp)
        assertEquals(listOf("cid:logo@firma.example"), gefragt)
    }

    @Test
    fun was_kein_bild_ist_oder_fehlt_wird_abgelehnt() {
        val skript = Abschottung.Bild("text/html", "<script>".toByteArray())
        assertEquals(403, antwort("https://cid.rustymail.invalid/x", inline = skript).status)
        assertEquals(403, antwort("https://cid.rustymail.invalid/y", inline = null).status)
        assertEquals(403, antwort("https://example.org/a.svg", erlaubt = true, fremd = skript).status)
    }

    @Test
    fun die_richtlinie_steht_im_kopf_und_sperrt_skript_und_fremdes() {
        val mitKopf = Abschottung.vorbereiten("<html><head><title>x</title></head><body>a</body></html>", false)
        assertTrue(mitKopf, mitKopf.startsWith("<head><meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(mitKopf, mitKopf.endsWith("</head><html><head><title>x</title></head><body>a</body></html>"))
        assertTrue(mitKopf.contains("script-src 'none'"))
        assertTrue(mitKopf.contains("img-src data: https://cid.rustymail.invalid;"))
        val nurKoerper = Abschottung.vorbereiten("<p>Hallo</p>", true)
        assertTrue(nurKoerper, nurKoerper.startsWith("<head><meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(nurKoerper.contains("img-src https: http: data:"))
        val mitDoctype = Abschottung.vorbereiten("<!DOCTYPE html><body>b</body>", false)
        assertTrue(mitDoctype, mitDoctype.startsWith("<!DOCTYPE html><head><meta"))
    }

    /**
     * Ein `>` in einem Attributwert beendet die Marke nicht. Wer `<head>` mit
     * einem Muster sucht, setzt die CSP in den Wert — und dort gilt sie nicht.
     * Deshalb steht unser Kopf vor allem, was aus der Mail kommt; davor nur
     * ein Doctype, damit die Mail nicht in den Quirks-Modus fällt.
     */
    @Test
    fun die_mail_kann_die_richtlinie_nicht_aus_dem_kopf_schieben() {
        val praepariert =
            listOf(
                """<head title=">"><body><img src="https://tracker.example/p.gif"></body>""",
                "<html><head title='>'><title>x</title></head><body>a</body></html>",
                """<!DOCTYPE html><html lang="de"><head data-x="<head>"><body>b</body></html>""",
                "<!doctype html>\n<HEAD\ttitle='>'>c",
                // Ein vertikaler Tab ist für HTML kein Leerzeichen: Text vor dem
                // Doctype, der Doctype zählt dann nicht mehr.
                "\u000B<!DOCTYPE html><head title=\">\">d",
            )
        val erwartet =
            Regex(
                """^(?:<!doctype[^>]*>)?<head><meta http-equiv="Content-Security-Policy" content="[^"]*">""",
                RegexOption.IGNORE_CASE,
            )
        for (html in praepariert) {
            val dokument = Abschottung.vorbereiten(html, fremdeErlaubt = false)
            assertTrue(dokument, erwartet.containsMatchIn(dokument))
            assertTrue(dokument, dokument.contains("img-src data: https://cid.rustymail.invalid;"))
        }
        // Der Doctype der Mail bleibt vorn — sonst ändert sich das Layout.
        val mitDoctype =
            Abschottung.vorbereiten("<!DOCTYPE html><html><head title=\">\"></head><body>e</body></html>", false)
        assertTrue(mitDoctype, mitDoctype.startsWith("<!DOCTYPE html><head><meta http-equiv="))
        val ohneDoctype = Abschottung.vorbereiten("\u000B<!DOCTYPE html><p>f</p>", false)
        assertTrue(ohneDoctype, ohneDoctype.startsWith("<head><meta http-equiv="))
    }

    @Test
    fun erkennt_fremde_bilder_und_hintergruende() {
        assertTrue(Abschottung.hatFremdes("""<img src="https://a.example/b.png">"""))
        assertTrue(Abschottung.hatFremdes("""<td background='http://a.example/b.png'>"""))
        assertTrue(Abschottung.hatFremdes("""<div style="background:url( 'https://a.example/c.jpg')">"""))
        assertFalse(Abschottung.hatFremdes("""<img src="cid:x"><a href="https://a.example">Link</a>"""))
    }

    /** Eine feste Vergrösserung nähme der WebView das Einpassen: Breite Tabellen wären rechts abgeschnitten. */
    @Test
    fun das_blatt_passt_breite_mails_ein_und_der_stil_der_mail_gewinnt() {
        val dokument = Abschottung.vorbereiten("<style>pre{white-space:pre}</style><pre>x</pre>", false)
        assertTrue(dokument, dokument.contains("""<meta name="viewport" content="width=device-width">"""))
        assertFalse(dokument, dokument.contains("initial-scale"))
        val eigener = dokument.indexOf("pre{white-space:pre-wrap}")
        assertTrue(dokument, eigener in 0 until dokument.indexOf("pre{white-space:pre}"))
    }

    /** Announcing dark is not enough: The WebView would draw black under the mail's dark text (#2031). As on iOS. */
    @Test
    fun only_a_mail_with_its_own_dark_version_goes_dark() {
        val light =
            listOf(
                "<p>a</p>",
                """<style>:root{color-scheme:light dark}</style><p style="color:#111">a</p>""",
                """<meta name="color-scheme" content="light dark"><p>a</p>""",
                "<style>@media (prefers-color-scheme: light){p{color:#111}}</style>",
            )
        for (html in light) assertFalse(html, Abschottung.hasDarkVersion(html))
        val dark =
            listOf(
                "<style>@media (prefers-color-scheme: dark){p{color:#fff}}</style>",
                "<style>@media(PREFERS-COLOR-SCHEME:dark){}</style>",
                """<p style="color:light-dark(#111,#eee)">a</p>""",
            )
        for (html in dark) assertTrue(html, Abschottung.hasDarkVersion(html))
    }
}
