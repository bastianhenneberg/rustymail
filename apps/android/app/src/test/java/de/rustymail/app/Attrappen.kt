package de.rustymail.app

import de.rustymail.app.kern.KernQuelle
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountInfo
import de.rustymail.core.Address
import de.rustymail.core.Body
import de.rustymail.core.CoreInterface
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.MessageInfo
import de.rustymail.core.ThreadSummary
import java.lang.reflect.Proxy

/**
 * Ein Kern ohne .so: Jeder Test überschreibt, was er braucht; jeder andere
 * Aufruf wirft und fällt damit auf, statt still etwas zu liefern.
 */
fun unbenutzterKern(): CoreInterface =
    Proxy.newProxyInstance(CoreInterface::class.java.classLoader, arrayOf(CoreInterface::class.java)) { _, methode, _ ->
        throw UnsupportedOperationException("Attrappe: ${methode.name} nicht vorgesehen")
    } as CoreInterface

fun quelle(kern: CoreInterface) = KernQuelle { kern }

fun konto(id: String = "k1") =
    AccountInfo(
        id = id,
        label = "$id@localhost",
        address = "$id@localhost",
        senderName = null,
        health = de.rustymail.core.Health.Good,
        unread = 0u,
        area = AccountArea.PRIVATE,
    )

fun ordner(
    pfad: String,
    rolle: FolderRole,
    ungelesen: UInt = 0u,
    konto: String = "k1",
) = FolderInfo(
    id = "$konto/$pfad",
    path = pfad,
    label = pfad,
    role = rolle,
    total = 10u,
    unread = ungelesen,
)

fun zeile(
    id: String,
    betreff: String = "Betreff $id",
    am: Long = 1_000L,
    ungelesen: Boolean = false,
) = ThreadSummary(
    threadId = id,
    subject = betreff,
    participants = listOf("Lena Sommer"),
    preview = "",
    lastMessageAt = am,
    count = 1u,
    unread = ungelesen,
    flagged = false,
    hasAttachment = false,
    snoozedUntil = null,
)

fun nachricht(
    id: String,
    koerper: Body,
    von: Address = Address("Lena Sommer", "lena@localhost"),
) = MessageInfo(
    id = id,
    threadId = "t1",
    subject = "Betreff",
    from = von,
    to = listOf(Address(null, "abgleich@localhost")),
    cc = emptyList(),
    bcc = emptyList(),
    sentAt = 1_765_800_000_000L,
    unread = true,
    body = koerper,
    attachments = emptyList(),
)
