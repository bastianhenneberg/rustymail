import SwiftUI
@preconcurrency import RustyMailKern

/// Why there is no answer: either an error, or that this account has not
/// agreed — that is a setting, not an error.
enum AssistantNotice: Equatable {
    case hint(String)
    case failed(String, settings: Bool)

    init(_ error: any Error) {
        switch error {
        case AssistantError.NoConsent:
            self = .hint(T.assistantNotEnabledNothingSent)
        case let error as AssistantError:
            self = .failed(assistantMessage(error), settings: settingsHelp(error))
        default:
            self = .failed(errorText(error), settings: false)
        }
    }
}

/// The frame of every card the assistant shows in a conversation.
struct AssistantCard<Content: View>: View {
    var failed = false
    @ViewBuilder let content: Content
    @Environment(\.farben) private var farben

    var body: some View {
        content
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(farben.flaeche, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(failed ? farben.fehler.opacity(0.5) : farben.linie ?? Color(uiColor: .separator)))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
    }
}

/// Name and origin of a suggestion, and the cross.
struct AssistantCardHead: View {
    let name: String
    let origin: String
    let close: () -> Void

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: "sparkles").foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.subheadline.weight(.semibold))
                Text(T.suggestionCheck(origin))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            AssistantCloseButton(close: close)
        }
    }
}

struct AssistantCloseButton: View {
    let close: () -> Void

    var body: some View {
        Button(T.close, systemImage: "xmark", action: close)
            .labelStyle(.iconOnly)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            .accessibilityIdentifier("zusammenfassungSchliessen")
    }
}

struct AssistantRunning: View {
    let sentence: String

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            ProgressView()
            Text(sentence)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// An error or a hint, with the way into the settings where they help.
struct AssistantNoticeBody: View {
    let notice: AssistantNotice
    let openSettings: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: failed ? "xmark.circle" : "info.circle")
                .foregroundStyle(failed ? farben.fehler : .secondary)
            VStack(alignment: .leading, spacing: 8) {
                Text(text)
                    .font(.subheadline)
                    .foregroundStyle(farben.text)
                    .fixedSize(horizontal: false, vertical: true)
                if settings {
                    Button(T.settingsAssistant, action: openSettings)
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .accessibilityIdentifier("zuAssistent")
                }
            }
        }
    }

    private var text: String {
        switch notice {
        case let .hint(text), let .failed(text, _): text
        }
    }

    private var failed: Bool {
        if case .failed = notice { true } else { false }
    }

    /// Without consent always, after an error where the settings can fix it.
    private var settings: Bool {
        switch notice {
        case .hint: true
        case let .failed(_, settings): settings
        }
    }
}

struct AssistantNoticeCard: View {
    let notice: AssistantNotice
    let openSettings: () -> Void
    let close: () -> Void

    var body: some View {
        AssistantCard(failed: failed) {
            HStack(alignment: .top, spacing: 8) {
                AssistantNoticeBody(notice: notice, openSettings: openSettings)
                Spacer(minLength: 8)
                AssistantCloseButton(close: close)
            }
        }
        // A container of its own, so the button inside keeps its identifier.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("zusammenfassungHinweis")
    }

    private var failed: Bool {
        if case .failed = notice { true } else { false }
    }
}

/// „{who} schreibt …“, and for Ollama that loading the model may take a while.
func runningSentence(_ sentence: (String) -> String, _ source: AssistantSource) -> String {
    let running = sentence(who(source))
    if case .ollama = source { return "\(running) \(T.ollamaMayLoadModel)" }
    return running
}
