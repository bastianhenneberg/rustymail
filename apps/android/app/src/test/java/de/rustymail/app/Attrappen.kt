package de.rustymail.app

import de.rustymail.app.kern.KernQuelle
import de.rustymail.kern.Adresse
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Koerper
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.ThreadZeile
import java.lang.reflect.Proxy

/**
 * Ein Kern ohne .so: Jeder Test überschreibt, was er braucht; jeder andere
 * Aufruf wirft und fällt damit auf, statt still etwas zu liefern.
 */
fun unbenutzterKern(): KernInterface =
    Proxy.newProxyInstance(KernInterface::class.java.classLoader, arrayOf(KernInterface::class.java)) { _, methode, _ ->
        throw UnsupportedOperationException("Attrappe: ${methode.name} nicht vorgesehen")
    } as KernInterface

fun quelle(kern: KernInterface) = KernQuelle { kern }

fun konto(id: String = "k1") =
    KontoAnsicht(
        id = id,
        beschriftung = "$id@localhost",
        adresse = "$id@localhost",
        absendername = null,
        gesundheit = de.rustymail.kern.Gesundheit.Gut,
        ungelesen = 0u,
    )

fun ordner(
    pfad: String,
    rolle: Ordnerrolle,
    ungelesen: UInt = 0u,
    konto: String = "k1",
) = OrdnerAnsicht(
    id = "$konto/$pfad",
    pfad = pfad,
    beschriftung = pfad,
    rolle = rolle,
    gesamt = 10u,
    ungelesen = ungelesen,
)

fun zeile(
    id: String,
    betreff: String = "Betreff $id",
    am: Long = 1_000L,
    ungelesen: Boolean = false,
) = ThreadZeile(
    threadId = id,
    betreff = betreff,
    beteiligte = listOf("Lena Sommer"),
    vorschau = "",
    letzteNachrichtAm = am,
    anzahl = 1u,
    ungelesen = ungelesen,
    markiert = false,
    hatAnhang = false,
    schlummertBis = null,
)

fun nachricht(
    id: String,
    koerper: Koerper,
    von: Adresse = Adresse("Lena Sommer", "lena@localhost"),
) = NachrichtAnsicht(
    id = id,
    threadId = "t1",
    betreff = "Betreff",
    von = von,
    an = listOf(Adresse(null, "abgleich@localhost")),
    kopie = emptyList(),
    blindkopie = emptyList(),
    gesendetAm = 1_765_800_000_000L,
    ungelesen = true,
    koerper = koerper,
    anhaenge = emptyList(),
)
