package de.rustymail.app.lesen

import de.rustymail.app.nachricht
import de.rustymail.kern.Adresse
import de.rustymail.kern.Dokument
import de.rustymail.kern.Faltung
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StapelTest {
    private fun gelesen(
        id: String,
        am: Long = 0,
    ) = nachricht(id, Koerper.Text("Text $id")).copy(ungelesen = false, gesendetAm = am)

    private fun faden(anzahl: Int) = (1..anzahl).map { gelesen("$it") }

    private fun zeilen(
        nachrichten: List<NachrichtAnsicht>,
        stapel: Stapel,
    ) = eintraege(nachrichten, stapel)
        .filterNot { it is Eintrag.Day }
        .map { if (it is Eintrag.Buendel) "+${it.anzahl}" else it.kennung }

    @Test
    fun offen_sind_anfangs_die_neueste_und_alle_ungelesenen() {
        val nachrichten = faden(5).map { if (it.id == "2") it.copy(ungelesen = true) else it }
        assertEquals(setOf("2", "5"), Stapel.anfangs(nachrichten).offen)
        assertEquals(emptySet<String>(), Stapel.anfangs(emptyList()).offen)
    }

    @Test
    fun zwischen_der_ersten_und_den_letzten_beiden_wird_gebuendelt() {
        assertEquals(listOf("1", "+4", "6", "7", "8"), zeilen(faden(8), Stapel(setOf("8"))))
        assertEquals((1..8).map { "$it" }, zeilen(faden(8), Stapel(setOf("8"), buendelOffen = true)))
    }

    /** Gegenprobe: Zwei oder drei Zugeklappte sind schneller gelesen als ein Bündel aufgemacht. */
    @Test
    fun kurze_strecken_bleiben_einzeln() {
        assertEquals(listOf("1", "2", "3", "4", "5"), zeilen(faden(5), Stapel(setOf("5"))))
        assertEquals(listOf("1", "+2", "4", "5", "6"), zeilen(faden(6), Stapel(setOf("6"))))
    }

    @Test
    fun eine_offene_nachricht_unterbricht_das_buendel() {
        assertEquals(1..3, buendel((1..10).map { it == 7 || it == 10 }))
        assertEquals(4..6, buendel((1..10).map { it == 4 || it == 10 }))
        assertEquals(1..3, buendel(List(6) { false }))
        assertNull(buendel(emptyList()))
    }

    @Test
    fun der_bezug_steht_nur_wo_ein_seitenstrang_ansetzt() {
        val nachrichten =
            listOf(
                gelesen("1").copy(vonMir = true),
                gelesen("2").copy(antwortAuf = "1", von = Adresse("Jana", "jana@localhost")),
                gelesen("3").copy(antwortAuf = "1"),
                gelesen("4").copy(antwortAuf = "2"),
                gelesen("5").copy(antwortAuf = "fehlt"),
            )
        assertEquals(
            listOf(null, null, "auf deine Nachricht", "auf Jana", null),
            nachrichten.indices.map { bezug(nachrichten, it) },
        )
    }

    @Test
    fun antworten_gilt_der_letzten_offenen_sonst_der_letzten() {
        assertEquals("2", antwortziel(faden(4), Stapel(setOf("1", "2")))?.id)
        assertEquals("4", antwortziel(faden(4), Stapel())?.id)
    }

    @Test
    fun die_vorschau_laesst_zitate_weg() {
        assertEquals(
            "Ja, gern. Gruß",
            vorschau(Koerper.Text(listOf("Ja, gern.", "", "> Kommst du?", "Gruß").joinToString("\n"))),
        )
    }

    @Test
    fun eine_eigene_antwort_rueckt_an_ihre_stelle_und_die_faltung_geht_mit() {
        val faltung = Faltung("kurz", 1u, null, null)
        val nachher =
            nachgezogen(
                listOf(gelesen("1", am = 10), gelesen("3", am = 30)),
                listOf(gelesen("3", am = 30).copy(faltung = faltung), gelesen("2", am = 20), gelesen("1", am = 10)),
            )
        assertEquals(listOf("1", "2", "3"), nachher.map { it.id })
        assertEquals(faltung, nachher.last().faltung)
    }

    /** Anderswo archiviert: Der Text bleibt stehen, während jemand ihn liest. */
    @Test
    fun ist_alles_weg_bleibt_stehen_was_dasteht() {
        assertEquals(faden(2), nachgezogen(faden(2), emptyList()))
        assertEquals(listOf("1"), nachgezogen(faden(2), faden(1)).map { it.id })
    }

    @Test
    fun die_gefaltete_fassung_gilt_fuer_original_und_schlichte_ansicht() {
        val kurz = Dokument(emptyList())
        val html = Koerper.Html(dokument = Dokument(emptyList()), textErsatz = "", html = "<p>neu</p><hr>alt")
        val brief = nachricht("n1", html).copy(faltung = Faltung("<p>neu</p>", 1u, null, null))
        val zerlegt = mutableListOf<String>()
        val fassungen =
            fassungen(listOf(brief, gelesen("n2"))) {
                zerlegt += it
                kurz
            }
        assertEquals(setOf("n1"), fassungen.keys)
        assertEquals(listOf("<p>neu</p>"), zerlegt)
        val zustand = GespraechZustand(listOf(brief), fassungen = fassungen)
        assertEquals("<p>neu</p>", (sichtbar(brief, zustand) as Koerper.Html).html)
        val offen = zustand.copy(stapel = zustand.stapel.verlaufUmklappen("n1"))
        assertEquals(html, sichtbar(brief, offen))
    }
}
