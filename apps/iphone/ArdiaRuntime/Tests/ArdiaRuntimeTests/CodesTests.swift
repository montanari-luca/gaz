import ArdiaCoreKit
import ArdiaShell
import CryptoKit
import Foundation
import LocalAuthentication
import Testing

@testable import ArdiaEnclave
@testable import ArdiaRuntime

struct CodesTests {
  @Test func `a sealed key survives being saved and refuses anything else`() throws {
    let sealed = SealedCodesKey(key: Data([1]), faces: Data([2]), encapsulated: Data([3]), body: Data([4]))
    let text = try #require(sealed.text)
    #expect(SealedCodesKey.read(text) == sealed)
    #expect(SealedCodesKey.read("") == nil)
    #expect(SealedCodesKey.read("not base64") == nil)
    #expect(SealedCodesKey.read(String(repeating: "A", count: SealedCodesKey.largest + 1)) == nil)
  }

  @Test func `a phone without faces offers no shortcut and a locked out one says not now`() {
    #expect(FaceLock.readiness(biometry: .none, refusal: nil) == .absent)
    #expect(FaceLock.readiness(biometry: .faceID, refusal: .biometryNotEnrolled) == .absent)
    #expect(FaceLock.readiness(biometry: .faceID, refusal: .passcodeNotSet) == .absent)
    #expect(FaceLock.readiness(biometry: .faceID, refusal: .biometryLockout) == .notNow)
    #expect(FaceLock.readiness(biometry: .faceID, refusal: .biometryNotAvailable) == .notNow)
  }

  @Test func `a lost key asks for the password and a cancelled face stays quiet`() {
    #expect(FaceLock.refusal(LAError(.userCancel)) == .Cancelled)
    #expect(FaceLock.refusal(LAError(.biometryLockout)) == .NotNow)
    #expect(FaceLock.refusal(CryptoKitError.authenticationFailure) == .Changed)
    #expect(FaceLock.refusal(CocoaError(.fileNoSuchFile)) == .Failed)
  }

  @Test func `a key sealed by other faces is never tried`() throws {
    let other = try #require(SealedCodesKey(key: Data([1]), faces: Data("other".utf8), encapsulated: Data([3]), body: Data([4])).text)
    #expect(throws: AuthenticatorDeviceError.self) { try FaceLock(reason: "Test").unseal(sealed: other, vault: "v") }
    #expect(throws: AuthenticatorDeviceError.Changed) { try FaceLock(reason: "Test").unseal(sealed: "broken", vault: "v") }
  }

  @Test func `lock delays map both ways`() {
    for delay in AuthenticatorLockDelay.allCases { #expect(CodesMapping.delay(CodesMapping.delay(delay)) == delay) }
  }
}
