import Network

/// Calls `onBack` when a network arrives: after a tunnel, after flight mode,
/// from Wi-Fi to mobile. Without it the watcher sits out the pause its failed
/// attempts have earned it, up to five minutes.
@MainActor
final class NetworkReturn {
    private let monitor = NWPathMonitor()
    private var change = NetworkChange()

    init(onBack: @escaping @MainActor () -> Void) {
        monitor.pathUpdateHandler = { [weak self] path in
            let interface = path.status == .satisfied ? path.availableInterfaces.first?.name ?? "" : nil
            MainActor.assumeIsolated {
                if self?.change.isReturn(interface) == true { onBack() }
            }
        }
        monitor.start(queue: .main)
    }

    deinit { monitor.cancel() }
}

/// Which report of the network is a return: every other one than before,
/// except the first, which only says how things are.
struct NetworkChange {
    private var last: String??

    /// `interface`: the one in use, `nil` without a network.
    mutating func isReturn(_ interface: String?) -> Bool {
        defer { last = .some(interface) }
        guard let last, let interface else { return false }
        return last != interface
    }
}
