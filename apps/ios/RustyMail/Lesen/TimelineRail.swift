import SwiftUI
@preconcurrency import RustyMailKern

/// Where things stand in the timeline. The line runs through the middle of
/// the circles; the text of a message starts right of them.
enum TimelineMetrics {
    static let circle: CGFloat = 32
    static let leading: CGFloat = 16
    static let lineX: CGFloat = leading + circle / 2
    static let lineWidth: CGFloat = 2
    /// Where the text of a card begins.
    static let content: CGFloat = leading + circle + 12
    /// Padding above the circle in a message row; its middle lies at `anchor`.
    static let top: CGFloat = 12
    static let anchor: CGFloat = top + circle / 2
    static let dayRow: CGFloat = 36
}

extension View {
    /// The line behind a row: from the top to `anchor` and from there to the
    /// bottom. The first row lacks the upper piece, the last the lower one.
    /// It lies under the content; the circle covers it and becomes a dot on it.
    /// `anchor` `nil`: the middle of the row.
    func timelineRail(above: Bool, below: Bool, anchor: CGFloat? = TimelineMetrics.anchor) -> some View {
        background(alignment: .topLeading) {
            TimelineRail(above: above, below: below, anchor: anchor)
        }
    }
}

private struct TimelineRail: View {
    let above: Bool
    let below: Bool
    let anchor: CGFloat?
    @Environment(\.farben) private var farben

    var body: some View {
        Canvas { context, size in
            var path = Path()
            let x = TimelineMetrics.lineX
            let anchor = anchor ?? size.height / 2
            if above {
                path.move(to: CGPoint(x: x, y: 0))
                path.addLine(to: CGPoint(x: x, y: min(anchor, size.height)))
            }
            if below {
                path.move(to: CGPoint(x: x, y: min(anchor, size.height)))
                path.addLine(to: CGPoint(x: x, y: size.height))
            }
            context.stroke(path, with: .style(farben.linie ?? Color(uiColor: .separator)), lineWidth: TimelineMetrics.lineWidth)
        }
        .accessibilityHidden(true)
    }
}

/// The circle of a message in the timeline. Own messages wear a ring in the
/// colour that means “own or chosen” in this app.
struct TimelineCircle: View {
    let message: MessageInfo
    @Environment(\.farben) private var farben

    var body: some View {
        // Initials and colour come from the core, as in the list.
        Absenderkreis(bild: senderAvatar(person: message.from), diameter: TimelineMetrics.circle)
            // Opaque behind the circle: the line ends at its edge, not inside a light colour.
            .background(Circle().fill(farben.grund ?? Color(uiColor: .systemBackground)))
            .overlay {
                if message.fromMe {
                    Circle().strokeBorder(farben.ungelesen.opacity(0.55), lineWidth: 2)
                        .padding(-3)
                }
            }
            .padding(.leading, TimelineMetrics.leading)
    }
}

/// “Montag, 21. Dezember · 14:32” on the line, with a dot where the line passes.
/// The time is that of the open message right below, if there is one.
struct DayRow: View {
    let ms: Int64
    /// Whether the time stands beside the date.
    let withTime: Bool
    let above: Bool
    let below: Bool
    @Environment(\.farben) private var farben

    var body: some View {
        ZStack(alignment: .leading) {
            Circle()
                .fill(farben.linie ?? Color(uiColor: .separator))
                .frame(width: 8, height: 8)
                .offset(x: TimelineMetrics.lineX - 4)
                .accessibilityHidden(true)
            Text(withTime ? "\(dayName(ms)) · \(timeOfDay(ms))" : dayName(ms))
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.leading, TimelineMetrics.content)
                .padding(.vertical, 8)
        }
        .frame(maxWidth: .infinity, minHeight: TimelineMetrics.dayRow, alignment: .leading)
        .timelineRail(above: above, below: below, anchor: nil)
        .accessibilityAddTraits(.isHeader)
        .accessibilityIdentifier("tag")
    }
}

/// The tint of an own message: barely there, enough to tell it apart.
extension Farben {
    var ownMessage: Color { ungelesen.opacity(0.07) }
}
