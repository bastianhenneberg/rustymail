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

    @Test
    fun inline_bilder_kommen_aus_der_nachricht_auch_ohne_zustimmung() {
        val html = Abschottung.vorbereiten("""<img src="cid:logo@firma.de">""", fremdeErlaubt = false)
        assertTrue(html, html.contains("https://cid.rustymail.invalid/logo%40firma.de"))
        val antwort = antwort("https://cid.rustymail.invalid/logo%40firma.de")
        assertEquals(200, antwort.status)
        assertEquals("image/png", antwort.medientyp)
        assertEquals(listOf("cid:logo@firma.de"), gefragt)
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
        assertTrue(mitKopf, mitKopf.startsWith("<html><head><meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(mitKopf.contains("script-src 'none'"))
        assertTrue(mitKopf.contains("img-src data: https://cid.rustymail.invalid;"))
        val nurKoerper = Abschottung.vorbereiten("<p>Hallo</p>", true)
        assertTrue(nurKoerper, nurKoerper.startsWith("<head><meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(nurKoerper.contains("img-src https: http: data:"))
        val mitDoctype = Abschottung.vorbereiten("<!DOCTYPE html><body>b</body>", false)
        assertTrue(mitDoctype, mitDoctype.startsWith("<!DOCTYPE html><head><meta"))
    }

    @Test
    fun erkennt_fremde_bilder_und_hintergruende() {
        assertTrue(Abschottung.hatFremdes("""<img src="https://a.example/b.png">"""))
        assertTrue(Abschottung.hatFremdes("""<td background='http://a.example/b.png'>"""))
        assertTrue(Abschottung.hatFremdes("""<div style="background:url( 'https://a.example/c.jpg')">"""))
        assertFalse(Abschottung.hatFremdes("""<img src="cid:x"><a href="https://a.example">Link</a>"""))
    }
}
