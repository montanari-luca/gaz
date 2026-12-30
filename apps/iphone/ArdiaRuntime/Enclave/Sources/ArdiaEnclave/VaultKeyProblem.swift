import CryptoKit
import CryptoTokenKit
import Foundation
import LocalAuthentication

nonisolated public enum VaultKeyProblem: Error, Hashable, Sendable {
  case passcodeRequired
  case cancelled
  case unavailable
  case keyLost
  case failed

  public init(_ error: LAError) {
    self =
      switch error.code {
      case .userCancel, .appCancel, .systemCancel, .userFallback: .cancelled
      case .passcodeNotSet: .passcodeRequired
      case .biometryLockout, .notInteractive, .biometryNotAvailable: .unavailable
      default: .failed
      }
  }

  public init(enclave error: any Error) {
    self =
      switch error {
      case let error as LAError: Self(error)
      case TKError.canceledByUser: .cancelled
      case CryptoKitError.underlyingCoreCryptoError: .failed
      case is CryptoKitError, HPKE.Errors.ciphertextTooShort, TKError.corruptedData, TKError.objectNotFound: .keyLost
      default: .failed
      }
  }
}
