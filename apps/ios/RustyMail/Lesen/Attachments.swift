import CoreTransferable
import QuickLook
import SwiftUI
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// The attachments of an open message, right of the timeline line. A tap
/// opens one in Quick Look (which can also save and print it); the share
/// button hands it to another app. The content comes from the core only when
/// it is asked for (`anhang`).
struct AttachmentList: View {
    let attachments: [AttachmentInfo]
    let quelle: any KernQuelle
    @State private var preview: URL?
    @State private var opening: String?
    @State private var failure: String?
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(attachments, id: \.id) { attachment in
                HStack(spacing: 12) {
                    Button {
                        Task { await open(attachment) }
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: symbol(attachment.mediaType))
                                .frame(width: 20)
                            VStack(alignment: .leading, spacing: 0) {
                                Text(attachment.fileName)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Text(ByteCountFormatter.string(fromByteCount: Int64(attachment.size), countStyle: .file))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            if opening == attachment.id { ProgressView().controlSize(.small) }
                        }
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Öffnet den Anhang")
                    .accessibilityIdentifier("anhang")
                    ShareLink(
                        item: AttachmentFile(id: attachment.id, quelle: quelle),
                        preview: SharePreview(attachment.fileName)
                    ) {
                        Label("Teilen", systemImage: "square.and.arrow.up")
                            .labelStyle(.iconOnly)
                            .frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("\(attachment.fileName) teilen")
                    .accessibilityIdentifier("anhangTeilen")
                }
                .font(.footnote)
            }
            if let failure {
                Text(failure).font(.caption).foregroundStyle(farben.fehler)
            }
        }
        .quickLookPreview($preview)
    }

    private func open(_ attachment: AttachmentInfo) async {
        opening = attachment.id
        defer { opening = nil }
        do {
            let content = try await quelle.kern().anhang(anhangId: attachment.id)
            preview = try AttachmentFile.write(content)
            failure = nil
        } catch {
            failure = alsMeldung(error)
        }
    }

    private func symbol(_ mediaType: String) -> String {
        let type = UTType(mimeType: mediaType)
        if type?.conforms(to: .image) == true { return "photo" }
        if type?.conforms(to: .pdf) == true { return "doc.richtext" }
        if type?.conforms(to: .audiovisualContent) == true { return "film" }
        if type?.conforms(to: .archive) == true { return "doc.zipper" }
        return "paperclip"
    }
}

/// An attachment as something to share: fetched from the core only when the
/// other app takes it.
struct AttachmentFile: Transferable {
    let id: String
    let quelle: any KernQuelle

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: .data) { file in
            let content = try await file.quelle.kern().anhang(anhangId: file.id)
            return SentTransferredFile(try write(content))
        }
    }

    /// Into a folder of its own under the app's temporary files, with the
    /// name from the mail made harmless: no folders, no hidden file. The
    /// system clears the folder; leaving it costs nothing.
    static func write(_ content: AttachmentContent) throws -> URL {
        let folder = URL.temporaryDirectory
            .appending(path: "attachments", directoryHint: .isDirectory)
            .appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: safeFileName(content.fileName))
        try content.content.write(to: file, options: [.atomic, .completeFileProtection])
        return file
    }
}

/// The last path part, without leading dots; “Anhang” when nothing is left.
func safeFileName(_ name: String) -> String {
    let lastPart = name.split(whereSeparator: { $0 == "/" || $0 == "\\" || $0 == ":" }).last.map(String.init) ?? ""
    let cleaned = lastPart.trimmingCharacters(in: .whitespacesAndNewlines)
        .drop { $0 == "." }
        .filter { !$0.isNewline && $0 != "\0" }
    return cleaned.isEmpty ? "Anhang" : String(cleaned)
}
