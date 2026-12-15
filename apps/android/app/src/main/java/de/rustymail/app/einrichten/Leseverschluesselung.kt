package de.rustymail.app.einrichten

/**
 * Ob der Posteingang über STARTTLS gelesen wird. Das folgt dem Port, wie
 * beim Senden (587): Die Wahl im Formular setzt den Port, damit nicht zwei
 * Angaben einander widersprechen können.
 */
internal fun leseStarttls(formular: Kontoformular): Boolean = formular.imapPort.trim() == LESEN_STARTTLS.toString()

/** Die Wahl im Formular: TLS (993) oder STARTTLS (143). */
internal fun leseverschluesselungWaehlen(
    formular: Kontoformular,
    starttls: Boolean,
): Kontoformular = formular.copy(imapPort = (if (starttls) LESEN_STARTTLS else LESEN_TLS).toString())

private const val LESEN_TLS = 993
private const val LESEN_STARTTLS = 143
