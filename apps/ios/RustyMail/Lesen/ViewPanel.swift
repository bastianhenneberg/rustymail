import SwiftUI
@preconcurrency import RustyMailKern

/// What can be changed about how one open message is shown (#12048): its
/// remote images, the shortened signature, the folded history, the plain view.
/// All of it sits in one panel behind a button in the header and takes no room
/// until someone opens it. As on Android (`ViewPanel.kt`).
struct ViewOptions {
    let message: MessageInfo
    let stack: Stapel
    /// `nil`: nothing in the mail comes from a foreign server.
    let images: RemoteImages?
    /// Whether the plain view is on; `nil` for a mail that has no other.
    let plain: Bool?

    private var historyOpen: Bool { stack.verlaufOffen.contains(message.id) }

    /// With the history open the mail is shown in full, signature included.
    var signatureLine: String? {
        guard let fold = message.quoteFold, fold.withoutSignature != nil, !historyOpen else { return nil }
        return fold.signatureLine
    }

    var signatureHidden: Bool { signatureLine != nil && !stack.signaturOffen.contains(message.id) }
    var history: Bool { message.quoteFold?.withoutQuote != nil }
    var historyHidden: Bool { history && !historyOpen }

    /// Something of the mail is not on the screen; the button says so by its colour.
    var shortened: Bool { signatureHidden || historyHidden || images?.allowed == false }

    /// Loading by itself is worth a row, a single "load" is not once it is done.
    var imageRow: Bool {
        guard let images else { return false }
        return !images.allowed || images.automatic
    }

    var any: Bool { plain != nil || signatureLine != nil || history || imageRow }
}

/// The remote images of a message: whether they load, and what the core says about the sender.
struct RemoteImages: Equatable {
    let allowed: Bool
    let sender: String
    let permission: RemoteContentPermission
    /// Loading because the sender is approved, not because of a tap.
    let automatic: Bool

    @MainActor
    init(_ messageId: String, _ source: Mailbilder) {
        let state = source.states[messageId]
        allowed = source.allowed(messageId)
        sender = state?.sender ?? ""
        permission = state?.permission ?? .notAllowed
        automatic = permission == .allowed && !source.erlaubt.contains(messageId)
    }
}

/// In the header beside the name: no row of its own.
struct ViewButton: View {
    @Binding var open: Bool
    let shortened: Bool

    var body: some View {
        Button { open.toggle() } label: {
            Image(systemName: open ? "chevron.up" : "chevron.down")
                .foregroundStyle(shortened ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                // Large enough for a thumb.
                .frame(width: 40, height: 32)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(T.viewOptions)
        .accessibilityIdentifier("viewOptions")
    }
}

/// Blocked images, in one narrow line with the way to load them. They tell the
/// sender that and when the mail was open: ask first. Tapping the text opens
/// the panel, where the reason stands in full.
struct BlockedImages: View {
    let images: RemoteImages
    let load: () -> Void
    let open: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(spacing: 12) {
            Button(action: open) {
                Text(images.permission == .unverified ? T.senderNotVerifiedShort : T.imagesBlockedShort)
                    .font(.footnote)
                    .foregroundStyle(farben.text)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button(action: load) {
                Text(T.loadImages).frame(minHeight: 36).contentShape(Rectangle())
            }
            .font(.footnote.weight(.medium))
            .accessibilityIdentifier("bilderLaden")
        }
        .padding(.horizontal, 16)
        .background(farben.flaeche)
    }
}

/// Everything there is to choose, one below the other.
struct ViewPanel: View {
    let options: ViewOptions
    let source: Mailbilder
    let fold: (@escaping (inout Stapel) -> Void) -> Void
    @Binding var plain: Bool
    @State private var failure: String?
    @Environment(\.farben) private var farben

    private var id: String { options.message.id }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if options.imageRow, let images = options.images { imageRow(images) }
            if let line = options.signatureLine {
                row(
                    T.signatureAsBefore(line),
                    options.signatureHidden ? T.wholeSignature : T.shortenSignature,
                    "signaturUmklappen"
                ) { fold { [id] in $0.signaturOffen.umschalten(id) } }
            }
            if options.history {
                row(
                    historyText(Int(options.message.quoteFold?.quotedCount ?? 0), hidden: options.historyHidden),
                    options.historyHidden ? T.showHistory : T.hideHistory,
                    "verlaufUmklappen"
                ) { fold { [id] in $0.verlaufOffen.umschalten(id) } }
            }
            if options.plain != nil {
                Button(plain ? T.originalView : T.plainView) { plain.toggle() }
                    .font(.footnote.weight(.medium))
                    .accessibilityIdentifier("plainView")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(farben.flaeche)
    }

    private func imageRow(_ images: RemoteImages) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(imageText(images))
                .font(.footnote)
                .foregroundStyle(farben.text)
                .fixedSize(horizontal: false, vertical: true)
            // Side by side when they fit, otherwise one below the other.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 16) { imageButtons(images) }
                VStack(alignment: .leading, spacing: 8) { imageButtons(images) }
            }
            .font(.footnote.weight(.medium))
        }
    }

    @ViewBuilder
    private func imageButtons(_ images: RemoteImages) -> some View {
        if images.allowed {
            Button(T.stopLoadingAutomatically) { act { try await source.revoke(images.sender) } }
                .accessibilityIdentifier("bilderNichtMehr")
        } else {
            Button(T.loadImages) { source.erlauben(id) }
                .accessibilityIdentifier("bilderLaden")
            if images.permission == .notAllowed, !images.sender.isEmpty {
                Button(T.alwaysLoadFrom(images.sender)) { act { try await source.approve(images.sender) } }
                    .accessibilityIdentifier("bilderImmer")
            }
        }
    }

    private func imageText(_ images: RemoteImages) -> String {
        if let failure { return failure }
        if images.allowed { return T.imagesLoadAutomaticallyFrom(images.sender) }
        return images.permission == .unverified ? T.senderUnverifiedImagesOff(images.sender) : T.imagesBlocked
    }

    private func act(_ work: @escaping @MainActor () async throws -> Void) {
        Task {
            do {
                try await work()
                failure = nil
            } catch {
                failure = errorText(error)
            }
        }
    }

    private func row(_ text: String, _ button: String, _ identifier: String, act: @escaping () -> Void) -> some View {
        HStack(spacing: 12) {
            Text(text)
                .font(.footnote)
                .foregroundStyle(farben.text)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(button, action: act)
                .font(.footnote.weight(.medium))
                .accessibilityIdentifier(identifier)
        }
    }
}

func historyText(_ quoted: Int, hidden: Bool) -> String {
    hidden ? T.quotedHidden(quoted) : T.historyShown
}
