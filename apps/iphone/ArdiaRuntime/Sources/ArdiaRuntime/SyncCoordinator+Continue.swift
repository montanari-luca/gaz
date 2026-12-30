import ArdiaCoreKit
import ArdiaShell
import Foundation

extension SyncCoordinator: ContinueDesk {
  public func pageToContinue(at now: Date) -> ArdiaShell.PageToContinue? {
    _ = continueChoices
    return runtime.pageToContinue(from: view, space: currentSpace(), at: now)
  }

  func continueChanged() {
    continueChoices += 1
    Task { await cycleNow() }
  }

  func noteUse() {
    guard isForeground, let snapshot = runtime.client?.tabs.snapshot() else { return }
    let open = Set(snapshot.open.map(\.id))
    usedAt = usedAt.filter { open.contains($0.key) }
    guard let used = snapshot.open.first(where: { $0.id == snapshot.selectedId && !$0.isPrivate }) else { return }
    usedAt[used.id] = clock().unixMilliseconds
  }
}
