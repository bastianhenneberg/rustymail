package de.rustymail.app.navigation

import de.rustymail.kern.Schreibart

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

    /** Eine HTML-Mail so, wie der Absender sie gemeint hat. */
    data class Original(
        val ordnerId: String,
        val threadId: String,
        val nachrichtId: String,
        val betreff: String,
    ) : Route

    data object Einstellungen : Route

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
        val art: Schreibart,
        val bezugNachrichtId: String? = null,
    ) : Schreibauftrag

    /** Ein Entwurf zum Weiterschreiben (`entwurfOeffnen`). */
    data class Entwurf(
        val ordnerId: String,
        val schluessel: String,
    ) : Schreibauftrag
}
