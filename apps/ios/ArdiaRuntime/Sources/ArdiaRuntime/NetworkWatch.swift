import Foundation
import Network

nonisolated struct NetworkState: Hashable, Sendable {
  var isReachable: Bool
  var interface: String?
}

nonisolated struct NetworkChange: Sendable {
  private var last: NetworkState?

  mutating func isBack(_ next: NetworkState) -> Bool {
    defer { last = next }
    return last != nil && last != next && next.isReachable
  }
}

protocol NetworkWatching: AnyObject {
  func watch(_ isBack: @escaping () -> Void)
}

final class NetworkWatch: NetworkWatching {
  private var monitor: NWPathMonitor?
  private var change = NetworkChange()
  private var isBack: (() -> Void)?

  func watch(_ isBack: @escaping () -> Void) {
    self.isBack = isBack
    guard monitor == nil else { return }
    let monitor = NWPathMonitor()
    monitor.pathUpdateHandler = { [weak self] path in
      let state = NetworkState(isReachable: path.status == .satisfied, interface: path.availableInterfaces.first?.name)
      Task { @MainActor in self?.saw(state) }
    }
    monitor.start(queue: DispatchQueue(label: "ardia.network"))
    self.monitor = monitor
  }

  private func saw(_ state: NetworkState) {
    if change.isBack(state) { isBack?() }
  }

  isolated deinit {
    monitor?.cancel()
  }
}
