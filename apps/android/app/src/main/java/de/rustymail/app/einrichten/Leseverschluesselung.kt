package de.rustymail.app.einrichten

/**
 * Die Wahl im Formular: TLS oder STARTTLS. Steht im Portfeld noch der übliche
 * Port der anderen Art (993 / 143), wird er mitgetauscht — einen eigenen Port
 * lässt die Wahl stehen, wie auf dem Desktop.
 */
internal fun leseverschluesselungWaehlen(
    formular: Kontoformular,
    starttls: Boolean,
): Kontoformular {
    val ueblich = formular.imapPort.isBlank() || formular.imapPort.trim() in setOf(LESEN_TLS, LESEN_STARTTLS)
    val port =
        when {
            !ueblich -> formular.imapPort
            starttls -> LESEN_STARTTLS
            else -> LESEN_TLS
        }
    return formular.copy(starttls = starttls, imapPort = port)
}

private const val LESEN_TLS = "993"
private const val LESEN_STARTTLS = "143"
