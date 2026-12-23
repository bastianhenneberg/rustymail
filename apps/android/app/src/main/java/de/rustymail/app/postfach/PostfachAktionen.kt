package de.rustymail.app.postfach

import de.rustymail.kern.Listenfilter
import de.rustymail.kern.Sortierung
import de.rustymail.kern.ThreadZeile

/** Welche Gespräche die Liste zeigt, und in welcher Folge. */
interface ListenAktionen {
    /** Nur diese Gespräche zeigen, bis ein Ordner gewählt wird. */
    fun filtern(filter: Listenfilter)

    /** Diesen Ordner künftig so sortieren. */
    fun sortieren(sortierung: Sortierung)

    /** Ältere Mails dieses Ordners vom Server holen. */
    fun aeltereHolen()
}

/** Was das Postfach tun kann; was mit gewählten Gesprächen geschieht, steht in [UmzugAktionen]. */
interface PostfachAktionen :
    UmzugAktionen,
    ListenAktionen,
    FlagActions {
    fun kontoWaehlen(kontoId: String)

    fun ordnerWaehlen(ordnerId: String)

    fun aktualisieren()

    fun mehr()

    fun oeffnen(zeile: ThreadZeile)

    fun schreiben()

    fun suchen()

    fun kontoHinzufuegen()

    fun einstellungen()

    fun meldungGezeigt()
}
