package de.rustymail.app.navigation

import de.rustymail.core.ComposeKind

/** Ein Bildschirm der App. Kein Geheimnis darin: Navigation 3 sichert Zustand nach dem Text der Route. */
sealed interface Route {
    /** Solange der Kern öffnet und die Konten gelesen werden. */
    data object Start : Route

    /** Ein Konto einrichten. [erstes]: Es gibt noch keins, also auch kein Zurück. */
    data class Einrichten(
        val erstes: Boolean,
    ) : Route

    data object Postfach : Route

    data class Gespraech(
        val ordnerId: String,
        val threadId: String,
        val betreff: String,
        val markiert: Boolean = false,
    ) : Route

    data class Schreiben(
        val auftrag: Schreibauftrag,
    ) : Route

    data class Suche(
        val kontoId: String,
    ) : Route

    data object Einstellungen : Route

    /** The assistant: source, key or address, consent per account. */
    data object Assistant : Route

    /** Ein Konto bearbeiten oder entfernen, samt Signatur. */
    data class Konto(
        val kontoId: String,
    ) : Route
}

/** Womit die Schreibmaske beginnt. */
sealed interface Schreibauftrag {
    /** Neu, Antwort oder Weiterleitung — vorbelegt vom Kern (`schreibvorlage`). */
    data class Vorlage(
        val kontoId: String,
        val art: ComposeKind,
        val bezugNachrichtId: String? = null,
    ) : Schreibauftrag

    /** Ein Entwurf zum Weiterschreiben (`entwurfOeffnen`). */
    data class Entwurf(
        val ordnerId: String,
        val schluessel: String,
    ) : Schreibauftrag
}
