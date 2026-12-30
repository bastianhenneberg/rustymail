package de.rustymail.app.kern

import de.rustymail.core.AccountArea
import de.rustymail.core.AccountChange
import de.rustymail.core.AccountInfo
import de.rustymail.core.AccountSettings
import de.rustymail.core.AssistantSource
import de.rustymail.core.AssistantState
import de.rustymail.core.AttachmentContent
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.BackfillResult
import de.rustymail.core.BrowserLogin
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.ComposeKind
import de.rustymail.core.ComposeTemplate
import de.rustymail.core.CoreInterface
import de.rustymail.core.Draft
import de.rustymail.core.DraftContent
import de.rustymail.core.DraftFile
import de.rustymail.core.EmptiedTrash
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.FolderSuggestion
import de.rustymail.core.Health
import de.rustymail.core.ListFilter
import de.rustymail.core.LoginResult
import de.rustymail.core.MessageInfo
import de.rustymail.core.MoveReceipt
import de.rustymail.core.NewAccount
import de.rustymail.core.OllamaAddressInfo
import de.rustymail.core.OutgoingMail
import de.rustymail.core.Provider
import de.rustymail.core.PushOutcome
import de.rustymail.core.PushServer
import de.rustymail.core.PushTarget
import de.rustymail.core.RefusedMoves
import de.rustymail.core.RemoteContentState
import de.rustymail.core.SearchResult
import de.rustymail.core.Signature
import de.rustymail.core.SignatureKind
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadPage
import de.rustymail.core.ThreadSummary
import de.rustymail.core.Tone
import de.rustymail.core.TrashContents
import de.rustymail.core.Watch
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/**
 * Der Kern, aber nie auf dem Hauptthread.
 *
 * UniFFI treibt die Zukunft eines `suspend`-Aufrufs auf dem Thread, der ihn
 * ruft: Ohne das hier läuft alles, was der Kern zwischen zwei Wartepunkten
 * tut, auf dem Hauptthread — SQLite, und vor allem der Zertifikatsprüfer.
 * Dessen Java-Hälfte holt für Let's-Encrypt-Ketten die Sperrliste aus dem
 * Netz, Android verbietet das auf dem Hauptthread
 * (`NetworkOnMainThreadException`), und jede TLS-Verbindung zu einem echten
 * Server scheitert mit „failed to call native verifier“ (#1858).
 *
 * Bewusst ausgeschrieben statt erzeugt: Eine neue Kernfunktion kompiliert erst,
 * wenn sie hier steht — vergessen kann sie niemand.
 */
@Suppress("TooManyFunctions")
class HintergrundKern(
    private val kern: CoreInterface,
    private val io: CoroutineDispatcher,
) : CoreInterface {
    private suspend fun <T> auf(aufruf: suspend CoreInterface.() -> T): T = withContext(io) { kern.aufruf() }

    override suspend fun finishLogin(callback: String): LoginResult = auf { finishLogin(callback) }

    override suspend fun beginLogin(
        provider: Provider,
        redirect: String,
        accountId: String?,
    ): BrowserLogin = auf { beginLogin(provider, redirect, accountId) }

    override suspend fun drafts(folderId: String): List<ThreadSummary> = auf { drafts(folderId) }

    override suspend fun syncDrafts(accountId: String) = auf { syncDrafts(accountId) }

    override suspend fun syncAccount(accountId: String) = auf { syncAccount(accountId) }

    override suspend fun attachToDraft(
        draftId: String,
        files: List<DraftFile>,
    ): List<AttachmentInfo> = auf { attachToDraft(draftId, files) }

    override suspend fun saveDraftImages(
        draftId: String,
        images: List<ComposeImage>,
    ) = auf { saveDraftImages(draftId, images) }

    override suspend fun removeDraftAttachment(
        draftId: String,
        attachmentId: String,
    ): List<AttachmentInfo> = auf { removeDraftAttachment(draftId, attachmentId) }

    override suspend fun openDraft(
        folderId: String,
        key: String,
    ): Draft = auf { openDraft(folderId, key) }

    override suspend fun saveDraft(
        draftId: String,
        state: Long,
        content: DraftContent,
    ): List<AttachmentInfo> = auf { saveDraft(draftId, state, content) }

    override suspend fun discardDraft(draftId: String) = auf { discardDraft(draftId) }

    override suspend fun setSignature(
        accountId: String,
        signature: String?,
    ) = auf { setSignature(accountId, signature) }

    override suspend fun signature(accountId: String): Signature = auf { signature(accountId) }

    override suspend fun setSignatureKind(
        accountId: String,
        kind: SignatureKind,
    ): Signature = auf { setSignatureKind(accountId, kind) }

    override suspend fun setHtmlSignature(
        accountId: String,
        html: String,
    ): Signature = auf { setHtmlSignature(accountId, html) }

    override suspend fun insertSignatureImage(
        accountId: String,
        file: DraftFile,
    ): Signature = auf { insertSignatureImage(accountId, file) }

    override suspend fun setSignatureDocument(
        accountId: String,
        document: ComposeDocument,
        images: List<ComposeImage>,
    ): Signature = auf { setSignatureDocument(accountId, document, images) }

    override suspend fun composeFormat(accountId: String): Boolean = auf { composeFormat(accountId) }

    override suspend fun setComposeFormat(
        accountId: String,
        formatted: Boolean,
    ) = auf { setComposeFormat(accountId, formatted) }

    override suspend fun setAccountArea(
        accountId: String,
        area: AccountArea,
    ) = auf { setAccountArea(accountId, area) }

    override suspend fun adoptSignatureImages(accountId: String): Signature = auf { adoptSignatureImages(accountId) }

    override suspend fun sync(folderId: String) = auf { sync(folderId) }

    override suspend fun attachment(attachmentId: String): AttachmentContent = auf { attachment(attachmentId) }

    override suspend fun reply(
        folderId: String,
        threadId: String,
        text: String,
    ) = auf { reply(folderId, threadId, text) }

    override suspend fun archive(
        folderId: String,
        threadId: String,
    ) = auf { archive(folderId, threadId) }

    override suspend fun watch(accountId: String): Watch = auf { watch(accountId) }

    override suspend fun checkDraft(
        draft: NewAccount,
        accountId: String?,
    ): Health = auf { checkDraft(draft, accountId) }

    override suspend fun remoteImage(address: String): AttachmentContent = auf { remoteImage(address) }

    override suspend fun remoteContentState(localIds: List<String>): List<RemoteContentState> =
        auf { remoteContentState(localIds) }

    override suspend fun setRemoteContent(sender: String) = auf { setRemoteContent(sender) }

    override suspend fun removeRemoteContent(sender: String) = auf { removeRemoteContent(sender) }

    override suspend fun remoteContentPermissions(): List<String> = auf { remoteContentPermissions() }

    override suspend fun setSeen(
        folderId: String,
        threadId: String,
        read: Boolean,
    ) = auf { setSeen(folderId, threadId, read) }

    override suspend fun thread(
        folderId: String,
        threadId: String,
    ): List<MessageInfo> = auf { thread(folderId, threadId) }

    override suspend fun syncSent(accountId: String): Boolean = auf { syncSent(accountId) }

    override suspend fun inlineImage(
        localId: String,
        contentId: String,
    ): AttachmentContent = auf { inlineImage(localId, contentId) }

    override suspend fun accounts(): List<AccountInfo> = auf { accounts() }

    override suspend fun createAccount(draft: NewAccount): String = auf { createAccount(draft) }

    override suspend fun editAccount(
        accountId: String,
        change: AccountChange,
    ) = auf { editAccount(accountId, change) }

    override suspend fun accountSettings(accountId: String): AccountSettings = auf { accountSettings(accountId) }

    override suspend fun removeAccount(accountId: String) = auf { removeAccount(accountId) }

    override suspend fun delete(
        folderId: String,
        threadId: String,
    ) = auf { delete(folderId, threadId) }

    override suspend fun setFlagged(
        folderId: String,
        threadId: String,
        flagged: Boolean,
    ) = auf { setFlagged(folderId, threadId, flagged) }

    override suspend fun message(localId: String): MessageInfo = auf { message(localId) }

    override suspend fun setMessagesSeen(
        folderId: String,
        threadId: String,
        localIds: List<String>,
        read: Boolean,
    ) = auf { setMessagesSeen(folderId, threadId, localIds, read) }

    override suspend fun pendingJobs(accountId: String): UInt = auf { pendingJobs(accountId) }

    override suspend fun folders(accountId: String): List<FolderInfo> = auf { folders(accountId) }

    override suspend fun composeTemplate(
        accountId: String,
        kind: ComposeKind,
        referenceLocalId: String?,
    ): ComposeTemplate = auf { composeTemplate(accountId, kind, referenceLocalId) }

    override suspend fun send(action: OutgoingMail) = auf { send(action) }

    override suspend fun fillInSearch(count: UInt): UInt = auf { fillInSearch(count) }

    override suspend fun search(
        accountId: String,
        query: String,
        count: UInt,
    ): SearchResult = auf { search(accountId, query, count) }

    override suspend fun searchOnServer(
        accountId: String,
        query: String,
        count: UInt,
    ): SearchResult = auf { searchOnServer(accountId, query, count) }

    override suspend fun threads(
        folderId: String,
        marker: String?,
        count: UInt,
    ): ThreadPage = auf { threads(folderId, marker, count) }

    override suspend fun threadList(
        folderId: String,
        filter: ListFilter,
        marker: String?,
        count: UInt,
        keep: String?,
    ): ThreadPage = auf { threadList(folderId, filter, marker, count, keep) }

    override suspend fun backfillOlder(folderId: String): BackfillResult = auf { backfillOlder(folderId) }

    override suspend fun sortOrder(folderId: String): SortOrder = auf { sortOrder(folderId) }

    override suspend fun setSortOrder(
        folderId: String,
        sortOrder: SortOrder,
    ) = auf { setSortOrder(folderId, sortOrder) }

    override suspend fun countUnread(accountId: String): Map<String, UInt> = auf { countUnread(accountId) }

    override suspend fun checkConnection(accountId: String): Health = auf { checkConnection(accountId) }

    override suspend fun preload(
        folderId: String,
        count: UInt,
    ): UInt = auf { preload(folderId, count) }

    override suspend fun processQueue(accountId: String): UInt = auf { processQueue(accountId) }

    override suspend fun nextWakeAt(accountId: String): Long? = auf { nextWakeAt(accountId) }

    override suspend fun wakeSnoozed(accountId: String): UInt = auf { wakeSnoozed(accountId) }

    override suspend fun snooze(
        folderId: String,
        threadIds: List<String>,
        until: Long,
    ): MoveReceipt = auf { snooze(folderId, threadIds, until) }

    override suspend fun sendDraft(draftId: String) = auf { sendDraft(draftId) }

    override suspend fun resolveDraftSubmission(
        draftId: String,
        sent: Boolean,
    ) = auf { resolveDraftSubmission(draftId, sent) }

    override suspend fun moveThreads(
        folderId: String,
        threadIds: List<String>,
        toFolderId: String,
    ): MoveReceipt = auf { moveThreads(folderId, threadIds, toFolderId) }

    override suspend fun putThreadsAway(
        folderId: String,
        threadIds: List<String>,
        target: FolderRole,
    ): MoveReceipt = auf { putThreadsAway(folderId, threadIds, target) }

    override suspend fun undoMove(receipt: MoveReceipt) = auf { undoMove(receipt) }

    override suspend fun retryMove(refused: RefusedMoves) = auf { retryMove(refused) }

    override suspend fun trashContents(folderId: String): TrashContents = auf { trashContents(folderId) }

    override suspend fun emptyTrash(contents: TrashContents): EmptiedTrash = auf { emptyTrash(contents) }

    // The assistant. The core's synchronous calls (SQLite, Keystore vault)
    // cannot be moved here without changing their signature: callers run
    // them on the IO dispatcher themselves (AssistantSettingsViewModel).

    override fun assistantSetting(): AssistantSource = kern.assistantSetting()

    override fun assistantConfigure(source: AssistantSource): AssistantSource = kern.assistantConfigure(source)

    override fun assistantEnable(): AssistantSource = kern.assistantEnable()

    override fun assistantCheckOllama(address: String): OllamaAddressInfo = kern.assistantCheckOllama(address)

    override suspend fun assistantOllamaModels(address: String): List<String> = auf { assistantOllamaModels(address) }

    override fun assistantSetKey(key: String) = kern.assistantSetKey(key)

    override fun assistantDeleteKey() = kern.assistantDeleteKey()

    override fun assistantHasKey(): Boolean = kern.assistantHasKey()

    override fun assistantConsent(accountId: String): Long? = kern.assistantConsent(accountId)

    override fun assistantGrantConsent(
        accountId: String,
        granted: Boolean,
    ): Long? = kern.assistantGrantConsent(accountId, granted)

    override suspend fun assistantSummarize(
        folderId: String,
        threadId: String,
    ): String = auf { assistantSummarize(folderId, threadId) }

    override suspend fun assistantSuggestReply(
        folderId: String,
        threadId: String,
        messageId: String,
        hint: String?,
    ): String = auf { assistantSuggestReply(folderId, threadId, messageId, hint) }

    override suspend fun assistantReviseReply(
        folderId: String,
        threadId: String,
        messageId: String,
        draft: String,
        instructions: List<String>,
    ): String = auf { assistantReviseReply(folderId, threadId, messageId, draft, instructions) }

    override suspend fun assistantSuggestFolder(
        folderId: String,
        threadId: String,
    ): FolderSuggestion? = auf { assistantSuggestFolder(folderId, threadId) }

    override suspend fun assistantProofread(
        accountId: String,
        text: String,
    ): String = auf { assistantProofread(accountId, text) }

    override suspend fun assistantRephrase(
        accountId: String,
        text: String,
        tone: Tone,
    ): String = auf { assistantRephrase(accountId, text, tone) }

    override fun assistantState(
        folderId: String,
        threadId: String,
    ): AssistantState = kern.assistantState(folderId, threadId)

    override fun assistantForgetState(
        folderId: String,
        threadId: String,
    ) = kern.assistantForgetState(folderId, threadId)

    override suspend fun pushServer(accountId: String): PushServer? = auf { pushServer(accountId) }

    override suspend fun pushSubscribe(
        accountId: String,
        deviceId: String,
        target: PushTarget,
    ) = auf { pushSubscribe(accountId, deviceId, target) }

    override suspend fun pushRenew(
        accountId: String,
        deviceId: String,
    ): Boolean = auf { pushRenew(accountId, deviceId) }

    override suspend fun pushUnsubscribe(
        accountId: String,
        deviceId: String,
    ) = auf { pushUnsubscribe(accountId, deviceId) }

    override suspend fun pushReceived(
        accountId: String,
        content: ByteArray,
    ): PushOutcome = auf { pushReceived(accountId, content) }
}
