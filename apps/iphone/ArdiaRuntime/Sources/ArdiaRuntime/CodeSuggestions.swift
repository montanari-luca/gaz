import ArdiaCoreKit
import AuthenticationServices
import Foundation

protocol CodeSuggestionStore {
  func isOn() async -> Bool
  func replace(_ suggestions: [AuthenticatorSuggestion]) async -> Bool
  func turnOn() async
  func chooseForSetup() async
}

struct SystemCodeSuggestions: CodeSuggestionStore {
  func isOn() async -> Bool { await ASCredentialIdentityStore.shared.state().isEnabled }

  func replace(_ suggestions: [AuthenticatorSuggestion]) async -> Bool {
    let store = ASCredentialIdentityStore.shared
    guard !suggestions.isEmpty else { return (try? await store.removeAllCredentialIdentities()) != nil }
    return (try? await store.replaceCredentialIdentities(suggestions.flatMap(Self.identities))) != nil
  }

  func turnOn() async {
    guard await !isOn() else {
      try? await ASSettingsHelper.openCredentialProviderAppSettings()
      return
    }
    _ = await ASSettingsHelper.requestToTurnOnCredentialProviderExtension()
  }

  func chooseForSetup() async { try? await ASSettingsHelper.openVerificationCodeAppSettings() }

  static func identities(_ suggestion: AuthenticatorSuggestion) -> [any ASCredentialIdentity] {
    suggestion.sites.map {
      ASOneTimeCodeCredentialIdentity(
        serviceIdentifier: ASCredentialServiceIdentifier(identifier: $0, type: .domain), label: suggestion.label, recordIdentifier: suggestion.id)
    }
  }
}

final class CodeSuggestions {
  private(set) var isOn: Bool?
  private let store: any CodeSuggestionStore
  private var kept: [AuthenticatorSuggestion]?
  private var wanted: [AuthenticatorSuggestion]?
  private var work: Task<Void, Never>?

  init(store: any CodeSuggestionStore) {
    self.store = store
  }

  func keep(_ suggestions: [AuthenticatorSuggestion]?) async {
    if let suggestions { wanted = suggestions }
    let before = work
    let next = Task {
      await before?.value
      await write()
    }
    work = next
    await next.value
  }

  func turnOn() async { await store.turnOn() }
  func chooseForSetup() async { await store.chooseForSetup() }

  private func write() async {
    let on = await store.isOn()
    isOn = on
    guard on else {
      kept = nil
      return
    }
    guard let wanted, wanted != kept, await store.replace(wanted) else { return }
    kept = wanted
  }
}
