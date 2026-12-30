import ArdiaCoreKit
import AuthenticationServices
import Foundation
import UIKit

nonisolated enum CodeTransfer {
  static let longestName = 60

  static func handed(_ data: ASExportedCredentialData) -> [AuthenticatorHanded] {
    data.accounts.flatMap(\.items).flatMap { item in
      item.credentials.compactMap { credential in
        guard case .totp(let code) = credential else { return nil }
        return AuthenticatorHanded(
          title: item.title, issuer: code.issuer ?? "", name: code.userName ?? "", secret: code.secret, hashing: hashing(code.algorithm),
          digits: code.digits, period: UInt32(code.period), addresses: item.scope?.urls.map(\.absoluteString) ?? [])
      }
    }
  }

  static func exported(
    _ handed: [AuthenticatorHanded], version: ASExportedCredentialData.FormatVersion, from app: String, named name: String, at date: Date
  ) -> ASExportedCredentialData {
    let account = ASImportableAccount(id: id(), userName: "", email: "", collections: [], items: handed.compactMap { item($0, at: date) })
    return ASExportedCredentialData(
      accounts: [account], formatVersion: version, exporterRelyingPartyIdentifier: app, exporterDisplayName: name, timestamp: date)
  }

  static func source(_ data: ASExportedCredentialData) -> String? {
    let name = data.exporterDisplayName.trimmingCharacters(in: .whitespacesAndNewlines)
    return name.isEmpty ? nil : String(name.prefix(longestName))
  }

  private static func item(_ handed: AuthenticatorHanded, at date: Date) -> ASImportableItem? {
    guard let period = UInt16(exactly: handed.period) else { return nil }
    let code = ASImportableCredential.TOTP(
      secret: handed.secret, period: period, digits: handed.digits, userName: handed.name.isEmpty ? nil : handed.name,
      algorithm: algorithm(handed.hashing), issuer: handed.issuer.isEmpty ? nil : handed.issuer)
    let urls = handed.addresses.compactMap(URL.init(string:))
    return ASImportableItem(
      id: id(), created: date, lastModified: date, title: handed.title, subtitle: handed.name.isEmpty ? nil : handed.name,
      scope: urls.isEmpty ? nil : ASImportableCredentialScope(urls: urls), credentials: [.totp(code)])
  }

  private static func id() -> Data { withUnsafeBytes(of: UUID().uuid) { Data($0) } }

  private static func hashing(_ algorithm: ASImportableCredential.TOTP.Algorithm) -> AuthenticatorHashing {
    switch algorithm {
    case .sha256: .sha256
    case .sha512: .sha512
    default: .sha1
    }
  }

  private static func algorithm(_ hashing: AuthenticatorHashing) -> ASImportableCredential.TOTP.Algorithm {
    switch hashing {
    case .sha1: .sha1
    case .sha256: .sha256
    case .sha512: .sha512
    }
  }
}

protocol CodeExchange {
  func take(_ token: UUID) async throws -> ASExportedCredentialData
  func send(_ handed: [AuthenticatorHanded]) async throws -> Bool
}

struct SystemCodeExchange: CodeExchange {
  func take(_ token: UUID) async throws -> ASExportedCredentialData { try await ASCredentialImportManager().importCredentials(token: token) }

  func send(_ handed: [AuthenticatorHanded]) async throws -> Bool {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    guard let window = scenes.first(where: { $0.activationState == .foregroundActive })?.keyWindow else { throw CocoaError(.featureUnsupported) }
    let manager = ASCredentialExportManager(presentationAnchor: window)
    do {
      let options = try await manager.requestExport()
      let bundle = Bundle.main
      let name = bundle.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "Gaz"
      try await manager.exportCredentials(
        CodeTransfer.exported(handed, version: options.formatVersion, from: bundle.bundleIdentifier ?? name, named: name, at: .now))
      return true
    } catch let error as ASAuthorizationError where error.code == .canceled {
      return false
    } catch is CancellationError {
      return false
    }
  }
}
