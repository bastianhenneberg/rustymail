import SwiftUI
import UIKit

/// Keeps the list where it is when rows leave or join it, and when choosing
/// begins or ends (#11980): the first row in sight that stays keeps its place
/// on the screen.
///
/// `List` keeps its position in points. If rows above the visible part go,
/// everything moves up by them; and when choosing ends, all rows are built
/// anew and count with estimated heights until they are on screen again.
/// SwiftUI has no way to hold on to a row in a `List`, so this corrects the
/// collection view below it, in the same pass in which it takes over the
/// change: nobody sees the wrong place.
@MainActor
final class ListAnchor {
    /// How the list stood before the change.
    struct Standing {
        /// All rows of the list, and the visible ones with their place on the screen.
        let order: [String]
        let inSight: [(id: String, place: CGFloat)]

        /// The row to hold, now that only `rows` are left, and where. If
        /// nothing in sight stays, the next one further down takes the top edge.
        func hold(_ rows: Set<String>, edge: CGFloat) -> (id: String, place: CGFloat)? {
            if let row = inSight.first(where: { rows.contains($0.id) }) { return row }
            guard let last = inSight.last.flatMap({ order.firstIndex(of: $0.id) }),
                  let next = order[last...].first(where: rows.contains) else { return nil }
            return (next, edge)
        }
    }

    /// Lies behind the list and leads to its collection view.
    fileprivate weak var probe: UIView?
    /// The rows have a section of their own, after the notice about the account.
    var section = 0

    private var rows: [String] = []
    private var standing: Standing?
    private var release: Task<Void, Never>?
    private var observation: NSKeyValueObservation?
    private weak var observed: UICollectionView?

    /// Before the rows change, or before choosing begins or ends (same rows).
    /// Changes in quick succession hold the place from before the first one.
    func willChange(from old: [String], to new: [String]) {
        rows = new
        if standing == nil, let list = collectionView() {
            standing = standing(old, list)
            observe(list)
        }
        letGoSoon()
    }

    private func standing(_ old: [String], _ list: UICollectionView) -> Standing? {
        let edge = list.contentOffset.y + list.adjustedContentInset.top
        // At the very top new mail is to be seen.
        guard edge > 1 else { return nil }
        let bottom = list.contentOffset.y + list.bounds.height - list.adjustedContentInset.bottom
        let inSight = list.indexPathsForVisibleItems
            .filter { $0.section == section && old.indices.contains($0.item) }
            .compactMap { list.layoutAttributesForItem(at: $0) }
            // Half a row at the bottom is none to hold on to: The list would
            // fill up above it with what one has already scrolled past.
            .filter { $0.frame.maxY > edge && $0.frame.maxY <= bottom + 1 }
            .sorted { $0.frame.minY < $1.frame.minY }
            .map { (id: old[$0.indexPath.item], place: $0.frame.minY - list.contentOffset.y) }
        return inSight.isEmpty ? nil : Standing(order: old, inSight: inSight)
    }

    private func observe(_ list: UICollectionView) {
        guard observed !== list else { return }
        observed = list
        observation = list.observe(\.contentSize) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.hold() }
        }
    }

    /// The collection view has taken over the change, or knows the heights better.
    private func hold() {
        guard let list = observed, let standing else { return }
        // The finger comes first.
        guard !list.isTracking else {
            self.standing = nil
            return
        }
        let inset = list.adjustedContentInset
        guard let held = standing.hold(Set(rows), edge: inset.top),
              let item = rows.firstIndex(of: held.id),
              // Still the old rows? (Below them is at most the end of the list.)
              section < list.numberOfSections, 0...1 ~= list.numberOfItems(inSection: section) - rows.count,
              let row = list.collectionViewLayout.layoutAttributesForItem(at: IndexPath(item: item, section: section))
        else { return }
        let end = max(list.contentSize.height + inset.bottom - list.bounds.height, -inset.top)
        let target = min(max(row.frame.minY - held.place, -inset.top), end)
        if abs(target - list.contentOffset.y) > 0.5 { list.contentOffset.y = target }
    }

    /// Heights settle within a moment; after that the list is free again.
    private func letGoSoon() {
        release?.cancel()
        release = Task {
            try? await Task.sleep(for: .milliseconds(600))
            if !Task.isCancelled { standing = nil }
        }
    }

    private func collectionView() -> UICollectionView? {
        var ancestor = probe?.superview
        while let view = ancestor {
            if let found = Self.search(view) { return found }
            ancestor = view.superview
        }
        return nil
    }

    private static func search(_ view: UIView) -> UICollectionView? {
        if let list = view as? UICollectionView { return list }
        for child in view.subviews {
            if let found = search(child) { return found }
        }
        return nil
    }
}

/// Goes behind the list.
struct ListAnchorProbe: UIViewRepresentable {
    let anchor: ListAnchor

    func makeUIView(context _: Context) -> Probe {
        Probe(anchor: anchor)
    }

    func updateUIView(_: Probe, context _: Context) {}

    /// SwiftUI also makes views it never shows: only the one in the window counts.
    final class Probe: UIView {
        private let anchor: ListAnchor

        init(anchor: ListAnchor) {
            self.anchor = anchor
            super.init(frame: .zero)
            isUserInteractionEnabled = false
            isAccessibilityElement = false
        }

        @available(*, unavailable)
        required init?(coder _: NSCoder) {
            fatalError("not from a storyboard")
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil { anchor.probe = self }
        }
    }
}
