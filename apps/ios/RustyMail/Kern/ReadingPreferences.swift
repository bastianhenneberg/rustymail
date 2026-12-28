import Foundation
import Observation

/// The font for mails that name none, as on the desktop (`mailschrift.rs`):
/// a generic family. The desktop can also name one installed font; on the
/// iPhone there is nothing sensible to choose from, so this file keeps the
/// second line empty — “system default”.
enum GenericFamily: String, CaseIterable, Sendable {
    /// The word in the file, as the desktop writes it.
    case sansSerif = "serifenlos"
    case serif

    var name: String {
        switch self {
        case .sansSerif: T.fontSansIos
        case .serif: T.fontSerif
        }
    }

    /// For the WebView: only where the mail sets no font itself.
    var css: String {
        switch self {
        case .sansSerif: "sans-serif"
        case .serif: "serif"
        }
    }
}

/// Where an open mail lists its attachments, as on Android (#12060). The raw
/// value is the word in the file.
enum AttachmentPlace: String, CaseIterable, Sendable {
    /// The default, as before.
    case above
    case below

    var name: String {
        switch self {
        case .above: T.attachmentsAbove
        case .below: T.attachmentsBelow
        }
    }
}

/// How mails read on this device: which way the conversation runs, where the
/// attachments stand and the font for mails without one. Like the appearance, each a small file next to
/// `darstellung` — it belongs to the device, not the account, and needs
/// neither core nor migration. Without a file: oldest first,
/// attachments above the mail, sans serif.
@MainActor
@Observable
final class ReadingPreferences {
    private(set) var order: TimeOrder
    private(set) var attachments: AttachmentPlace
    private(set) var font: GenericFamily
    private let orderFile: URL
    private let attachmentsFile: URL
    private let fontFile: URL

    /// `folder` is where `darstellung` lies.
    init(folder: URL) {
        let orderFile = folder.appending(path: "conversation_order")
        let attachmentsFile = folder.appending(path: "attachment_place")
        let fontFile = folder.appending(path: "mailschrift")
        self.orderFile = orderFile
        self.attachmentsFile = attachmentsFile
        self.fontFile = fontFile
        order = Self.firstLine(orderFile).flatMap(TimeOrder.init(rawValue:)) ?? .oldestFirst
        attachments = Self.firstLine(attachmentsFile).flatMap(AttachmentPlace.init(rawValue:)) ?? .above
        font = Self.firstLine(fontFile).flatMap(GenericFamily.init(rawValue:)) ?? .sansSerif
    }

    func set(_ new: TimeOrder) {
        order = new
        Self.write(new.rawValue, orderFile)
    }

    func set(_ new: AttachmentPlace) {
        attachments = new
        Self.write(new.rawValue, attachmentsFile)
    }

    func set(_ new: GenericFamily) {
        font = new
        // Second line: no particular font, as the desktop reads it.
        Self.write("\(new.rawValue)\n", fontFile)
    }

    private static func firstLine(_ file: URL) -> String? {
        (try? String(contentsOf: file, encoding: .utf8))?
            .split(whereSeparator: \.isNewline).first
            .map { $0.trimmingCharacters(in: .whitespaces) }
    }

    /// Atomic: an interrupted write leaves the old choice. If it fails, the
    /// choice holds until the next start.
    private static func write(_ text: String, _ file: URL) {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? Data("\(text)\n".utf8).write(to: file, options: .atomic)
    }
}
