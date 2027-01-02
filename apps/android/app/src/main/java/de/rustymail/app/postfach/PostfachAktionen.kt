package de.rustymail.app.postfach

import de.rustymail.app.kern.AreaFilter
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadSummary

/** Welche Gespräche die Liste zeigt, und in welcher Folge. */
interface ListenAktionen {
    /** Nur diese Gespräche zeigen, bis ein Ordner gewählt wird. */
    fun filtern(filter: ListFilter)

    /** Diesen Ordner künftig so sortieren. */
    fun sortieren(sortierung: SortOrder)

    /** Ältere Mails dieses Ordners vom Server holen. */
    fun aeltereHolen()
}

/** „Papierkorb leeren“: count and ask, then delete or leave it. */
interface TrashActions {
    fun askEmptyTrash()

    fun confirmEmptyTrash()

    fun cancelEmptyTrash()
}

/** "Alle · Privat · Geschäftlich" above the accounts. */
interface AreaActions {
    /** Show only the accounts of this area. */
    fun chooseArea(filter: AreaFilter)
}

/** Was das Postfach tun kann; was mit gewählten Gesprächen geschieht, steht in [UmzugAktionen]. */
interface PostfachAktionen :
    UmzugAktionen,
    ListenAktionen,
    FlagActions,
    ReplyActions,
    TrashActions,
    AreaActions {
    fun kontoWaehlen(kontoId: String)

    fun ordnerWaehlen(ordnerId: String)

    fun aktualisieren()

    /** "Jetzt abgleichen" at an account in the drawer. */
    fun syncAccount(accountId: String)

    fun mehr()

    fun oeffnen(zeile: ThreadSummary)

    fun schreiben()

    fun suchen()

    fun kontoHinzufuegen()

    fun einstellungen()

    fun meldungGezeigt()
}
