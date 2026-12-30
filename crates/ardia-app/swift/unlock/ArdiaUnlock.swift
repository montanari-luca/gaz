import CryptoKit
import Foundation
import LocalAuthentication

private enum Outcome: Int32 {
  case done = 0
  case cancelled = 1
  case notNow = 2
  case changed = 3
  case failed = 4
}

private enum Ready: Int32 {
  case absent = 0
  case notNow = 1
  case ready = 2
}

private struct Refused: Error {
  let outcome: Outcome
}

private struct Sealed: Codable {
  var version = 1
  let fingers: Data
  let key: Data
  let sender: Data
  let box: Data
}

private let purpose = Data("ardia-otp-device/1".utf8)

private func outcome(of error: Error) -> Outcome {
  if let refused = error as? Refused {
    return refused.outcome
  }
  guard let code = (error as? LAError)?.code else {
    return .failed
  }
  switch code {
  case .userCancel, .appCancel, .systemCancel, .userFallback:
    return .cancelled
  case .biometryLockout, .biometryNotAvailable, .notInteractive:
    return .notNow
  case .biometryNotEnrolled:
    return .changed
  default:
    return .failed
  }
}

private func ready(_ context: LAContext) -> Ready {
  guard SecureEnclave.isAvailable else {
    return .absent
  }
  var problem: NSError?
  if context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &problem) {
    return .ready
  }
  guard context.biometryType != .none, problem?.code != LAError.Code.biometryNotEnrolled.rawValue else {
    return .absent
  }
  return .notNow
}

private func boxKey(_ secret: SharedSecret, sender: Data, vault: Data) -> SymmetricKey {
  secret.hkdfDerivedSymmetricKey(
    using: SHA256.self, salt: sender, sharedInfo: purpose + vault, outputByteCount: 32)
}

private func seal(_ plain: Data, vault: Data) throws -> Data {
  let context = LAContext()
  guard ready(context) == .ready, let fingers = context.evaluatedPolicyDomainState else {
    throw Refused(outcome: .notNow)
  }
  var problem: Unmanaged<CFError>?
  guard
    let access = SecAccessControlCreateWithFlags(
      nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage, .biometryCurrentSet], &problem)
  else {
    problem?.release()
    throw Refused(outcome: .failed)
  }
  let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(accessControl: access)
  let sender = P256.KeyAgreement.PrivateKey()
  let senderKey = sender.publicKey.x963Representation
  let secret = try sender.sharedSecretFromKeyAgreement(with: key.publicKey)
  let box = try AES.GCM.seal(
    plain, using: boxKey(secret, sender: senderKey, vault: vault), authenticating: vault)
  guard let combined = box.combined else {
    throw Refused(outcome: .failed)
  }
  return try JSONEncoder().encode(
    Sealed(fingers: fingers, key: key.dataRepresentation, sender: senderKey, box: combined))
}

private func open(_ sealed: Data, vault: Data, reason: String) throws -> Data {
  let sealed = try JSONDecoder().decode(Sealed.self, from: sealed)
  guard sealed.version == 1 else {
    throw Refused(outcome: .failed)
  }
  let context = LAContext()
  context.localizedFallbackTitle = ""
  switch ready(context) {
  case .absent: throw Refused(outcome: .changed)
  case .notNow: throw Refused(outcome: .notNow)
  case .ready: break
  }
  guard context.evaluatedPolicyDomainState == sealed.fingers else {
    throw Refused(outcome: .changed)
  }
  let answered = DispatchSemaphore(value: 0)
  var problem: Error?
  context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason) { agreed, error in
    problem = agreed ? nil : error ?? Refused(outcome: .failed)
    answered.signal()
  }
  answered.wait()
  if let problem {
    throw problem
  }
  let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(
    dataRepresentation: sealed.key, authenticationContext: context)
  let sender = try P256.KeyAgreement.PublicKey(x963Representation: sealed.sender)
  let secret = try key.sharedSecretFromKeyAgreement(with: sender)
  return try AES.GCM.open(
    AES.GCM.SealedBox(combined: sealed.box),
    using: boxKey(secret, sender: sealed.sender, vault: vault), authenticating: vault)
}

private func copy(
  _ made: Data, to out: UnsafeMutablePointer<UInt8>?, room: Int, length: UnsafeMutablePointer<Int>?
) -> Outcome {
  guard let out, let length, made.count <= room else {
    return .failed
  }
  made.copyBytes(to: out, count: made.count)
  length.pointee = made.count
  return .done
}

private func bytes(_ start: UnsafePointer<UInt8>?, _ count: Int) -> Data {
  start.map { Data(bytes: $0, count: count) } ?? Data()
}

@_cdecl("ardia_unlock_ready")
public func ardiaUnlockReady() -> Int32 {
  ready(LAContext()).rawValue
}

@_cdecl("ardia_unlock_seal")
public func ardiaUnlockSeal(
  _ plain: UnsafePointer<UInt8>?, _ plainCount: Int, _ vault: UnsafePointer<UInt8>?, _ vaultCount: Int,
  _ out: UnsafeMutablePointer<UInt8>?, _ room: Int, _ length: UnsafeMutablePointer<Int>?
) -> Int32 {
  do {
    let made = try seal(bytes(plain, plainCount), vault: bytes(vault, vaultCount))
    return copy(made, to: out, room: room, length: length).rawValue
  } catch {
    return outcome(of: error).rawValue
  }
}

@_cdecl("ardia_unlock_open")
public func ardiaUnlockOpen(
  _ sealed: UnsafePointer<UInt8>?, _ sealedCount: Int, _ vault: UnsafePointer<UInt8>?, _ vaultCount: Int,
  _ reason: UnsafePointer<CChar>?,
  _ out: UnsafeMutablePointer<UInt8>?, _ room: Int, _ length: UnsafeMutablePointer<Int>?
) -> Int32 {
  do {
    let made = try open(
      bytes(sealed, sealedCount), vault: bytes(vault, vaultCount),
      reason: reason.map { String(cString: $0) } ?? "")
    return copy(made, to: out, room: room, length: length).rawValue
  } catch {
    return outcome(of: error).rawValue
  }
}
