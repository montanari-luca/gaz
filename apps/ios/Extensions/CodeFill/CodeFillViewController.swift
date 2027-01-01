import ArdiaSystem
import AuthenticationServices
import SwiftUI
import UIKit

final class CodeFillViewController: ASCredentialProviderViewController {
  private var model: CodeFillModel?

  override func provideCredentialWithoutUserInteraction(for credentialRequest: any ASCredentialRequest) {
    refuse(credentialRequest.type == .oneTimeCode ? .userInteractionRequired : .credentialIdentityNotFound)
  }

  override func prepareInterfaceToProvideCredential(for credentialRequest: any ASCredentialRequest) {
    guard credentialRequest.type == .oneTimeCode, let id = credentialRequest.credentialIdentity.recordIdentifier else {
      return refuse(.credentialIdentityNotFound)
    }
    show(.account(id)) { [weak self] in self?.fill($0) }
  }

  override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
    show(.choose(origins: serviceIdentifiers.compactMap(Self.origin))) { [weak self] in self?.fill($0) }
  }

  override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) { refuse(.credentialIdentityNotFound) }

  override func prepareInterfaceForUserChoosingTextToInsert() {
    show(.choose(origins: [])) { [weak self] in self?.insert($0) }
  }

  static func origin(_ service: ASCredentialServiceIdentifier) -> String? {
    switch service.type {
    case .domain: CodeFillRequest.origin(domain: service.identifier)
    case .URL: CodeFillRequest.origin(address: service.identifier)
    default: nil
    }
  }

  private func show(_ request: CodeFillRequest, finish: @escaping (CodeFillOutcome) -> Void) {
    let model = CodeFillModel(source: CoreCodeFill(), request: request, finish: finish)
    self.model = model
    for child in children {
      child.willMove(toParent: nil)
      child.view.removeFromSuperview()
      child.removeFromParent()
    }
    let host = UIHostingController(rootView: CodeFillView(model: model))
    addChild(host)
    host.view.frame = view.bounds
    host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(host.view)
    host.didMove(toParent: self)
  }

  private func fill(_ outcome: CodeFillOutcome) {
    guard let code = given(outcome) else { return }
    extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: code))
  }

  private func insert(_ outcome: CodeFillOutcome) {
    guard let code = given(outcome) else { return }
    extensionContext.completeRequest(withTextToInsert: code)
  }

  private func given(_ outcome: CodeFillOutcome) -> String? {
    switch outcome {
    case .code(let code): return code
    case .cancelled: refuse(.userCanceled)
    case .notFound: refuse(.credentialIdentityNotFound)
    }
    return nil
  }

  private func refuse(_ code: ASExtensionError.Code) { extensionContext.cancelRequest(withError: ASExtensionError(code)) }
}
