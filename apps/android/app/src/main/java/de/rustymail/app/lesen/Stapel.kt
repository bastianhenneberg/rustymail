package de.rustymail.app.lesen

import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

/**
 * Was in einem Gespräch offen steht. Ein Gespräch ist ein Stapel: Neues ist
 * offen, Bekanntes eine Zeile, viel Bekanntes ein Bündel — wie auf dem Desktop.
 */
data class Stapel(
    /** Nachrichten, die ganz zu sehen sind. */
    val offen: Set<String> = emptySet(),
    /** Nachrichten, deren zitierter Verlauf gezeigt wird. */
    val verlaufOffen: Set<String> = emptySet(),
    /** Nachrichten, deren wiederholte Signatur ganz gezeigt wird. */
    val signaturOffen: Set<String> = emptySet(),
    /** Ältere gelesene stehen als „N weitere“, bis jemand das Bündel öffnet. */
    val buendelOffen: Boolean = false,
) {
    fun nachrichtUmklappen(id: String) = copy(offen = offen.umschalten(id))

    fun verlaufUmklappen(id: String) = copy(verlaufOffen = verlaufOffen.umschalten(id))

    fun signaturUmklappen(id: String) = copy(signaturOffen = signaturOffen.umschalten(id))

    fun buendelOeffnen() = copy(buendelOffen = true)

    private fun Set<String>.umschalten(id: String) = if (id in this) this - id else this + id

    companion object {
        /** Beim Öffnen: die neueste und alle ungelesenen. */
        fun anfangs(nachrichten: List<NachrichtAnsicht>) =
            Stapel(
                offen =
                    nachrichten
                        .filterIndexed { stelle, nachricht ->
                            nachricht.ungelesen || stelle == nachrichten.lastIndex
                        }.map { it.id }
                        .toSet(),
            )
    }
}

/** Was im Gespräch untereinander steht. */
internal sealed interface Eintrag {
    val kennung: String

    data class Offen(
        val nachricht: NachrichtAnsicht,
        val bezug: String?,
    ) : Eintrag {
        override val kennung get() = nachricht.id
    }

    data class Zu(
        val nachricht: NachrichtAnsicht,
        val bezug: String?,
    ) : Eintrag {
        override val kennung get() = nachricht.id
    }

    data class Buendel(
        val anzahl: Int,
    ) : Eintrag {
        override val kennung get() = "buendel"
    }

    /** A new day begins; [at] is the time of its first message. */
    data class Day(
        val date: LocalDate,
        val at: Long,
    ) : Eintrag {
        override val kennung get() = "day-$date"
    }
}

/**
 * The conversation as a timeline, oldest first: a [Eintrag.Day] wherever the
 * date changes, then the messages. A bundle stands at its first message and
 * has no day of its own: after it, a day row appears whenever the next message
 * is on another day than the last row shown. (The desktop compares with the
 * bundle's last day instead; on the emulator that put a Monday reply under
 * „Sonntag“.)
 */
internal fun eintraege(
    nachrichten: List<NachrichtAnsicht>,
    stapel: Stapel,
    zone: ZoneId = ZoneId.systemDefault(),
): List<Eintrag> {
    val gebuendelt = if (stapel.buendelOffen) null else buendel(nachrichten.map { it.id in stapel.offen })
    val entries = mutableListOf<Eintrag>()
    var lastDay: LocalDate? = null
    nachrichten.forEachIndexed { stelle, nachricht ->
        val day = Instant.ofEpochMilli(nachricht.gesendetAm).atZone(zone).toLocalDate()
        if (gebuendelt != null && stelle in gebuendelt) {
            if (stelle == gebuendelt.first) entries += Eintrag.Buendel(gebuendelt.count())
            return@forEachIndexed
        }
        if (day != lastDay) entries += Eintrag.Day(day, nachricht.gesendetAm)
        lastDay = day
        entries +=
            if (nachricht.id in stapel.offen) {
                Eintrag.Offen(nachricht, bezug(nachrichten, stelle))
            } else {
                Eintrag.Zu(nachricht, bezug(nachrichten, stelle))
            }
    }
    return entries
}

/**
 * Welche zugeklappten Nachrichten als „N weitere“ zusammengefasst stehen: in
 * einer Strecke zugeklappter nach der ersten alle bis auf die letzten beiden,
 * und nur, wenn es mindestens zwei sind. Die erste bleibt sichtbar (wie fing
 * es an?), die letzten beiden vor dem Offenen auch (worauf antwortet das?).
 */
internal fun buendel(offen: List<Boolean>): IntRange? {
    var anfang = 1
    for (stelle in 1..offen.size) {
        if (stelle < offen.size && !offen[stelle]) continue
        if (stelle - anfang >= STRECKE) return anfang until stelle - EINZELN
        anfang = stelle + 1
    }
    return null
}

/** So viele Zugeklappte hintereinander ergeben ein Bündel; weniger sind schneller gelesen als geöffnet. */
private const val STRECKE = 4

/** So viele vor der nächsten offenen Nachricht bleiben einzeln. */
private const val EINZELN = 2

/**
 * Auf wen eine Nachricht antwortet — nur, wenn es nicht die direkt darüber
 * ist. Dort versteht es sich von selbst; nötig ist der Hinweis, wo ein
 * Seitenstrang ansetzt.
 */
internal fun bezug(
    nachrichten: List<NachrichtAnsicht>,
    stelle: Int,
): String? {
    val ziel = nachrichten[stelle].antwortAuf?.let { auf -> nachrichten.firstOrNull { it.id == auf } }
    return when {
        ziel == null || ziel.id == nachrichten.getOrNull(stelle - 1)?.id -> null
        ziel.vonMir -> "auf deine Nachricht"
        else -> "auf ${name(ziel.von)}"
    }
}

/** Worauf „Antworten“ sich bezieht: die letzte offene Nachricht; sind alle zu, die letzte. */
internal fun antwortziel(
    nachrichten: List<NachrichtAnsicht>,
    stapel: Stapel,
): NachrichtAnsicht? = nachrichten.lastOrNull { it.id in stapel.offen } ?: nachrichten.lastOrNull()

/** Der Anfang des Textes für die Zeile einer zugeklappten Nachricht, ohne Zitate. */
internal fun vorschau(koerper: Koerper): String {
    val text =
        when (koerper) {
            is Koerper.Text -> koerper.inhalt
            is Koerper.Html -> koerper.textErsatz
        }
    return text
        .lineSequence()
        .map { it.trim() }
        .filter { it.isNotEmpty() && !it.startsWith('>') }
        .joinToString(" ")
        .take(VORSCHAU)
}

private const val VORSCHAU = 160

/**
 * Zieht ein offenes Gespräch auf den Stand des Kerns nach. Was schon dasteht,
 * behält seinen Körper; neu sind Flagge, Bezug und Faltung, denn die rechnet
 * der Kern über das ganze Gespräch. Eine eigene Antwort aus „Gesendet“ kommt
 * oft später als ihre Nachfolgerin und rückt an ihre Stelle.
 *
 * Ist von dem, was dasteht, nichts mehr im Ordner (anderswo archiviert oder
 * gelöscht), bleibt es stehen: Niemandem wird der Text weggezogen, den er
 * gerade liest.
 */
internal fun nachgezogen(
    bisher: List<NachrichtAnsicht>,
    frisch: List<NachrichtAnsicht>,
): List<NachrichtAnsicht> {
    val alte = bisher.associateBy { it.id }
    if (alte.isNotEmpty() && frisch.none { it.id in alte }) return bisher
    return frisch
        .map { neu ->
            alte[neu.id]?.copy(ungelesen = neu.ungelesen, antwortAuf = neu.antwortAuf, faltung = neu.faltung) ?: neu
        }.sortedBy { it.gesendetAm }
}
