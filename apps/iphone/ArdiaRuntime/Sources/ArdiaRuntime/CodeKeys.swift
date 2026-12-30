import ArdiaCoreKit
import ArdiaDesign
import CryptoKit
import CryptoTokenKit
import Foundation
import LocalAuthentication
import Security

nonisolated struct SealedCodesKey: Codable, Hashable, Sendable {
  static let largest = 16 * 1024

  var key: Data
  var faces: Data
  var encapsulated: Data
  var body: Data

  var text: String? { (try? JSONEncoder().encode(self))?.base64EncodedString() }

  static func read(_ text: String) -> SealedCodesKey? {
    guard text.utf8.count <= largest, let data = Data(base64Encoded: text) else { return nil }
    return try? JSONDecoder().decode(SealedCodesKey.self, from: data)
  }
}

nonisolated final class FaceLock: AuthenticatorDeviceLock {
  static let suite = HPKE.Ciphersuite.P256_SHA256_AES_GCM_256
  static let info = Data("ardia-authenticator-device/v1".utf8)

  private let reason: String

  init(reason: String) {
    self.reason = reason
  }

  static func biometry() -> LABiometryType {
    let context = LAContext()
    _ = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
    return context.biometryType
  }

  func readiness() -> AuthenticatorDeviceReadiness {
    guard SecureEnclave.isAvailable else { return .absent }
    let context = LAContext()
    var error: NSError?
    if context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error) { return .ready }
    return Self.readiness(biometry: context.biometryType, refusal: error.flatMap { LAError.Code(rawValue: $0.code) })
  }

  static func readiness(biometry: LABiometryType, refusal: LAError.Code?) -> AuthenticatorDeviceReadiness {
    guard biometry != .none else { return .absent }
    return switch refusal {
    case .biometryNotEnrolled, .passcodeNotSet: .absent
    default: .notNow
    }
  }

  private static func faces(_ context: LAContext) -> Data? {
    guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
    return context.domainState.biometry.stateHash
  }

  func seal(key: Data, vault: String) throws -> String {
    guard let faces = Self.faces(LAContext()) else { throw AuthenticatorDeviceError.NotNow }
    guard
      let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, [.privateKeyUsage, .biometryCurrentSet], nil),
      let device = try? SecureEnclave.P256.KeyAgreement.PrivateKey(accessControl: access),
      var sender = try? HPKE.Sender(recipientKey: device.publicKey, ciphersuite: Self.suite, info: Self.info),
      let body = try? sender.seal(key, authenticating: Data(vault.utf8)),
      let text = SealedCodesKey(key: device.dataRepresentation, faces: faces, encapsulated: sender.encapsulatedKey, body: body).text
    else { throw AuthenticatorDeviceError.Failed }
    return text
  }

  func unseal(sealed: String, vault: String) throws -> Data {
    guard let sealed = SealedCodesKey.read(sealed) else { throw AuthenticatorDeviceError.Changed }
    let context = LAContext()
    context.localizedReason = reason
    context.localizedFallbackTitle = ""
    guard let faces = Self.faces(context) else { throw AuthenticatorDeviceError.NotNow }
    guard faces == sealed.faces else { throw AuthenticatorDeviceError.Changed }
    do {
      let device = try SecureEnclave.P256.KeyAgreement.PrivateKey(dataRepresentation: sealed.key, authenticationContext: context)
      var recipient = try HPKE.Recipient(privateKey: device, ciphersuite: Self.suite, info: Self.info, encapsulatedKey: sealed.encapsulated)
      return try recipient.open(sealed.body, authenticating: Data(vault.utf8))
    } catch {
      throw Self.refusal(error)
    }
  }

  static func refusal(_ error: any Error) -> AuthenticatorDeviceError {
    switch EnclavePresenceKeys.problem(error) {
    case .cancelled: .Cancelled
    case .unavailable, .passcodeRequired: .NotNow
    case .keyLost: .Changed
    case .failed: .Failed
    }
  }

  func forget(vault: String) {}
}

nonisolated final class SiteKeys: AuthenticatorSiteKeys {
  static let service = AppIdentity.current.identifier("authenticator-sites")

  private func item(_ vault: String) -> KeychainItem { KeychainItem(service: Self.service, account: vault, access: .afterFirstUnlock) }

  func read(vault: String) -> Data? { try? item(vault).read() }
  func save(vault: String, key: Data) -> Bool { (try? item(vault).write(key)) != nil }
  func forget(vault: String) { item(vault).delete() }
}
