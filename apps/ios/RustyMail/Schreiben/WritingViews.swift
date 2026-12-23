import SwiftUI
import UIKit
@preconcurrency import RustyMailKern

/// The five directions, in the order of the desktop.
private var tones: [(tone: Tone, name: String)] {
    [
        (.shorter, T.toneShorter),
        (.friendlier, T.toneFriendlier),
        (.moreFormal, T.toneMoreFormal),
        (.moreCasual, T.toneMoreCasual),
        (.clearer, T.toneClearer),
    ]
}

/// The entries in the form's „Mehr“ menu.
struct WritingItems: View {
    let writing: WritingAssistant

    var body: some View {
        Section {
            Button(T.proofread, systemImage: "sparkles") { writing.proofread() }
                .accessibilityIdentifier("rechtschreibung")
        }
        Section(T.rephraseHow) {
            ForEach(tones, id: \.tone) { tone, name in
                Button(name) { writing.rephrase(tone) }
            }
        }
    }
}

/// The same entries for the toolbar above the keyboard.
@MainActor
func writingMenu(_ writing: WritingAssistant) -> UIMenu {
    UIMenu(children: [
        UIAction(title: T.proofread, image: UIImage(systemName: "sparkles")) { _ in writing.proofread() },
        UIMenu(title: T.rephraseHow, options: .displayInline, children: tones.map { tone, name in
            UIAction(title: name) { _ in writing.rephrase(tone) }
        }),
    ])
}

/// Above a suggested reply: from whom, and what is still to fill in.
struct SuggestionLabel: View {
    let origin: String
    let gaps: [String]
    let close: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "sparkles").foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                Text(T.suggestionCheck(origin)).font(.footnote.weight(.semibold))
                if !gaps.isEmpty {
                    Text(T.gapsToFill(gaps.count, gaps.joined(separator: " ")))
                        .font(.footnote)
                        .accessibilityIdentifier("luecken")
                }
            }
            Spacer(minLength: 8)
            Button(T.close, systemImage: "xmark", action: close)
                .labelStyle(.iconOnly)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
        }
        .padding(10)
        .background(farben.flaeche, in: RoundedRectangle(cornerRadius: 10))
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("vorschlagHinweis")
    }
}

/// „Übernommen · Rückgängig“, for a few seconds.
struct RevisionApplied: View {
    let undo: () -> Void
    let gone: () -> Void

    var body: some View {
        HStack {
            Text(T.revisionApplied)
            Spacer()
            Button(T.undo, action: undo)
                .accessibilityIdentifier("ueberarbeitungZurueck")
        }
        .font(.footnote)
        .padding(10)
        .background(.thinMaterial, in: RoundedRectangle(cornerRadius: 10))
        .padding(.horizontal)
        .task {
            try? await Task.sleep(for: .seconds(8))
            if !Task.isCancelled { gone() }
        }
    }
}

/// Preview, progress, error or a plain sentence. Nothing is changed before
/// „Übernehmen“; swiping it down discards. The text rolls, the buttons stay.
struct WritingSheet: View {
    let panel: WritingAssistant.Panel
    let writing: WritingAssistant
    let umgebung: Umgebung
    @State private var settingsOpen = false
    @Environment(\.farben) private var farben

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    switch panel {
                    case let .running(sentence): AssistantRunning(sentence: sentence)
                    case let .preview(preview): PreviewBody(preview: preview)
                    case let .trouble(notice): AssistantNoticeBody(notice: notice) { settingsOpen = true }
                    case let .note(text): Text(text)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
            }
            .accessibilityIdentifier("ueberarbeitung")
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if case .preview = panel {
                    ToolbarItem(placement: .cancellationAction) {
                        // Symbols: between two words „Rechtschreibung“ does not fit.
                        Button(T.discard, systemImage: "xmark") { writing.close() }
                            .accessibilityIdentifier("ueberarbeitungVerwerfen")
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(T.apply, systemImage: "checkmark") { writing.adopt() }
                            .accessibilityIdentifier("ueberarbeitungUebernehmen")
                    }
                } else {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(running ? T.cancel : T.close) { writing.close() }
                            .accessibilityIdentifier("ueberarbeitungSchliessen")
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .sheet(isPresented: $settingsOpen, onDismiss: { Task { await writing.refresh() } }) {
            NavigationStack {
                AssistantSettingsScreen(umgebung: umgebung)
                    .toolbar { Button(T.done) { settingsOpen = false } }
            }
        }
    }

    private var title: String {
        guard case let .preview(preview) = panel else { return T.assistant }
        return preview.rephrased ? T.rephrase : T.proofread
    }

    private var running: Bool {
        if case .running = panel { true } else { false }
    }
}

private struct PreviewBody: View {
    let preview: WritingAssistant.Preview
    @Environment(\.farben) private var farben

    var body: some View {
        Text(T.suggestionCheck(preview.origin))
            .font(.caption)
            .foregroundStyle(.secondary)
        if preview.lost > 0 {
            Text(T.formattingLost(preview.lost))
                .font(.subheadline)
                .foregroundStyle(farben.fehler)
                .accessibilityIdentifier("formatverlust")
        }
        if preview.rephrased {
            part(T.textBefore, preview.old)
            part(T.textAfter, preview.new)
        } else {
            Text(compared(preview.pieces, removed: farben.fehler, added: addedColor))
                .textSelection(.enabled)
        }
    }

    private func part(_ name: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
            Text(text).textSelection(.enabled)
        }
    }
}

/// Green that reads as text on both grounds.
private let addedColor = Color(uiColor: UIColor { traits in
    traits.userInterfaceStyle == .dark
        ? UIColor(red: 0.60, green: 0.76, blue: 0.47, alpha: 1)
        : UIColor(red: 0.25, green: 0.42, blue: 0.12, alpha: 1)
})

/// Removed red and struck through, added green and underlined: not by colour alone.
///
/// Between the old and the new word stands a zero-width space. Without it iOS
/// takes „pastpasst“ for one word and hyphenates it at the end of the line,
/// with a hyphen that looks struck out.
func compared(_ pieces: [DiffPiece], removed: Color, added: Color) -> AttributedString {
    var before: DiffKind?
    return pieces.reduce(into: AttributedString()) { whole, piece in
        if before == .removed, piece.kind == .added { whole += AttributedString("\u{200B}") }
        before = piece.kind
        var part = AttributedString(piece.text)
        switch piece.kind {
        case .same:
            break
        case .removed:
            part.foregroundColor = removed
            part.strikethroughStyle = .single
        case .added:
            part.foregroundColor = added
            part.underlineStyle = .single
        }
        whole += part
    }
}
