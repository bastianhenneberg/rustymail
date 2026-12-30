import SwiftUI
@preconcurrency import RustyMailKern

/// Eine offene Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie
/// auf dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht“
/// zeigt stattdessen das flache Dokument des Kerns. Beide zeigen die gefaltete
/// Fassung. Was fehlt und was sich umstellen lässt, steht im ``ViewPanel``.
struct Nachrichtenkarte: View {
    let nachricht: MessageInfo
    let bezug: String?
    /// Was davon zu sehen ist, ohne Verlauf und wiederholte Signatur.
    let koerper: Body
    let stapel: Stapel
    let umklappen: (@escaping (inout Stapel) -> Void) -> Void
    /// `nil`: Eine einzelne Nachricht zuzuklappen liesse nichts zu lesen übrig.
    let zuklappen: (() -> Void)?
    let bilder: Mailbilder
    let sperre: Sperre
    let schreiben: (ComposeKind) -> Void
    let verweis: (URL) -> Void
    /// The timeline line comes from above / goes on below.
    let above: Bool
    let below: Bool
    /// The mail font from the settings, for mails that name none.
    let font: GenericFamily
    /// Above or below the mail, from the settings.
    let attachmentPlace: AttachmentPlace
    /// For attachments, fetched only when opened or shared.
    let quelle: any KernQuelle
    /// The day row right above carries the time already.
    let timeAbove: Bool
    @State private var schlicht = false
    @State private var panelOpen = false
    @State private var hatFremdes = false
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 12) {
                TimelineCircle(message: nachricht)
                HStack(alignment: .top, spacing: 8) {
                    Nachrichtenkopf(nachricht: nachricht, bezug: bezug, timeAbove: timeAbove, fold: zuklappen)
                    HStack(spacing: 0) {
                        if options.any { ViewButton(open: $panelOpen, shortened: options.shortened) }
                        menue
                    }
                }
            }
            .padding(.trailing, 16)
            .padding(.vertical, TimelineMetrics.top)
            // Outside the header: it is a button that folds the message.
            if attachmentPlace == .above { attachmentList }
            // Above the mail, not in it: with a long history "Verlauf
            // ausblenden" stays within reach.
            if panelOpen, options.any {
                ViewPanel(options: options, source: bilder, fold: umklappen, plain: $schlicht)
            } else if let images = options.images, !images.allowed {
                BlockedImages(images: images, load: { bilder.erlauben(nachricht.id) }, open: { panelOpen = true })
            }
            if let html {
                switch sperre {
                case .laedt:
                    ProgressView().frame(maxWidth: .infinity).padding()
                case let .da(regeln) where !schlicht:
                    Originalblatt(
                        html: html, nachrichtId: nachricht.id, bilder: bilder, regeln: regeln, font: font,
                        versagt: { schlicht = true }, verweis: verweis
                    )
                case .da, .fehlt:
                    text
                }
            } else {
                text
            }
            if attachmentPlace == .below { attachmentList.padding(.top, 8) }
        }
        .timelineRail(above: above, below: below)
        .background(nachricht.fromMe ? farben.ownMessage : .clear)
        .onChange(of: html, initial: true) { _, new in hatFremdes = new.map(Abschottung.hatFremdes) ?? false }
    }

    @ViewBuilder
    private var attachmentList: some View {
        let attachments = nachricht.attachments.filter { !$0.inline }
        if !attachments.isEmpty {
            AttachmentList(attachments: attachments, quelle: quelle)
                .padding(.leading, TimelineMetrics.content)
                .padding(.trailing, 4)
                .padding(.bottom, 8)
        }
    }

    private var options: ViewOptions {
        var original = false
        if html != nil, case .da = sperre { original = true }
        // The plain view only names images, it loads none.
        let images = original && !schlicht && hatFremdes ? RemoteImages(nachricht.id, bilder) : nil
        return ViewOptions(message: nachricht, stack: stapel, images: images, plain: original ? schlicht : nil)
    }

    private var html: String? {
        guard case let .html(_, _, html) = koerper, !html.allSatisfy(\.isWhitespace) else { return nil }
        return html
    }

    private var text: some View {
        Koerperansicht(koerper: koerper)
            .fontDesign(font == .serif ? .serif : .default)
            .schemaschrift(farben)
            .tint(farben.verweis)
            // Right of the line, like the header.
            .padding(.leading, TimelineMetrics.content)
            .padding(.trailing, 16)
            .padding(.top, 8)
            .padding(.bottom, 16)
    }

    private var menue: some View {
        Menu {
            Button(T.reply, systemImage: "arrowshape.turn.up.left") { schreiben(.reply) }
            Button(T.replyAll, systemImage: "arrowshape.turn.up.left.2") { schreiben(.replyAll) }
            Button(T.forward, systemImage: "arrowshape.turn.up.right") { schreiben(.forward) }
        } label: {
            Label(T.moreAboutMessage, systemImage: "ellipsis")
                .labelStyle(.iconOnly)
                // Gross genug für den Daumen.
                .frame(width: 44, height: 32)
                .contentShape(Rectangle())
        }
        .accessibilityIdentifier("nachrichtMehr")
    }
}

/// Absender und Empfänger. A tap on the name shows the address, one anywhere
/// else folds the message.
struct Nachrichtenkopf: View {
    let nachricht: MessageInfo
    let bezug: String?
    let timeAbove: Bool
    let fold: (() -> Void)?
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                SenderAddress(address: nachricht.from.address) {
                    Absendername(nachricht: nachricht, schrift: .headline)
                }
                // Only the first message of a day has its time beside the date.
                if !timeAbove {
                    Spacer(minLength: 0)
                    Text(timeOfDay(nachricht.sentAt))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .allowsHitTesting(false)
                }
            }
            if let bezug { Bezugszeile(text: bezug).allowsHitTesting(false) }
            let an = nachricht.to + nachricht.cc
            if !an.isEmpty {
                Text(T.toNames(an.map(name).joined(separator: ", ")))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .allowsHitTesting(false)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .schemaschrift(farben)
        // Behind the header, not around it: a button in a button gets no taps.
        .background {
            if let fold {
                Button(action: fold) { Color.clear.contentShape(Rectangle()) }
                    .buttonStyle(.plain)
                    .accessibilityLabel(T.collapsesMessage)
                    .accessibilityIdentifier("zuklappen")
            }
        }
    }
}

/// Eine bekannte Nachricht als Zeile: Absender, Zeit, Anfang des Textes. Antippen klappt auf.
struct Zugeklappt: View {
    let nachricht: MessageInfo
    let bezug: String?
    let above: Bool
    let below: Bool
    let aufklappen: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        Button(action: aufklappen) {
            HStack(alignment: .top, spacing: 12) {
                TimelineCircle(message: nachricht)
                closedText
            }
            .padding(.trailing, 16)
            .padding(.vertical, TimelineMetrics.top)
            .frame(maxWidth: .infinity, alignment: .leading)
            .schemaschrift(farben)
            .contentShape(Rectangle())
            .timelineRail(above: above, below: below)
            .background(nachricht.fromMe ? farben.ownMessage : .clear)
        }
        .buttonStyle(.plain)
        .accessibilityHint(T.expandsMessage)
        .accessibilityIdentifier("zugeklappt")
    }

    private var closedText: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                if nachricht.unread {
                    Circle().fill(farben.ungelesen).frame(width: 8, height: 8)
                        .accessibilityLabel(T.unreadA11y)
                }
                Absendername(nachricht: nachricht, schrift: .subheadline.weight(nachricht.unread ? .bold : .regular))
                Spacer(minLength: 0)
                Text(timeOfDay(nachricht.sentAt))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let bezug { Bezugszeile(text: bezug) }
            Text(vorschau(nachricht.body))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
    }
}

/// „3 ältere Nachrichten“: ältere gelesene. Antippen löst das Bündel für dieses Gespräch auf.
struct Buendelzeile: View {
    let anzahl: Int
    let above: Bool
    let below: Bool
    let oeffnen: () -> Void

    var body: some View {
        Button(action: oeffnen) {
            Label(T.olderMessages(anzahl), systemImage: "chevron.up.chevron.down")
                .font(.footnote.weight(.medium))
                .foregroundStyle(.secondary)
                .padding(.leading, TimelineMetrics.content)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
                .timelineRail(above: above, below: below, anchor: nil)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("buendel")
    }
}

/// Der Name, bei eigenen Nachrichten mit „Du“ dahinter. Ein langer Name weicht der Marke.
private struct Absendername: View {
    let nachricht: MessageInfo
    let schrift: Font

    var body: some View {
        HStack(spacing: 8) {
            Text(name(nachricht.from))
                .font(schrift)
                .lineLimit(1)
            if nachricht.fromMe { DuMarke() }
        }
    }
}

/// In der Farbe, die in dieser App „eigen oder gewählt“ heisst.
private struct DuMarke: View {
    @Environment(\.farben) private var farben
    private var farbe: Color { farben.ungelesen }

    var body: some View {
        Text(T.you)
            .font(.caption2.weight(.medium))
            .foregroundStyle(farbe)
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(farbe.opacity(0.12), in: RoundedRectangle(cornerRadius: 4))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(farbe.opacity(0.4)))
            .fixedSize()
    }
}

/// „↳ auf Jana Albrecht“: wo ein Seitenstrang ansetzt.
private struct Bezugszeile: View {
    let text: String

    var body: some View {
        Text("↳ \(text)")
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
    }
}

/// Der Name, sonst die Adresse.
func name(_ adresse: Address) -> String {
    guard let name = adresse.name, !name.allSatisfy(\.isWhitespace) else { return adresse.address }
    return name
}
