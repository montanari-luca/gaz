import ArdiaCoreKit
import ArdiaDesign
import Foundation

nonisolated final class SiteKeys: AuthenticatorSiteKeys {
  static let service = AppIdentity.current.identifier("authenticator-sites")

  private func item(_ vault: String) -> KeychainItem { KeychainItem(service: Self.service, account: vault, access: .afterFirstUnlock) }

  func read(vault: String) -> Data? { try? item(vault).read() }
  func save(vault: String, key: Data) -> Bool { (try? item(vault).write(key)) != nil }
  func forget(vault: String) { item(vault).delete() }
}
