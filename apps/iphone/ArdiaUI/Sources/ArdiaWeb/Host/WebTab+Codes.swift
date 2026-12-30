#if canImport(UIKit) && canImport(WebKit)
import ArdiaDesign
import ArdiaShell
import Foundation
import WebKit

public struct PageCodes {
  static let world = WKContentWorld.world(name: "ArdiaCodeField")

  let source: any AuthenticatorCodes
  let script: String
}

extension WebSession {
  public func offerCodes(from source: any AuthenticatorCodes, script: String) {
    codes = PageCodes(source: source, script: script)
    codesWatch?.cancel()
    codesWatch = Task { [weak self] in
      for await _ in Observations({ source.state }) {
        guard let self else { return }
        for id in self.tabIDsInUse { self.existingTab(id)?.watchForCodes() }
      }
    }
  }
}

extension WebTab {
  private var codeOrigin: String? {
    guard state.failure == nil, state.shownSecurity == .secure else { return nil }
    return AuthenticatorSite.origin(of: pageURL?.absoluteString)
  }

  public var codeOffer: AuthenticatorOffer {
    guard let field = state.codeField, let source = session?.codes?.source, source.state.offers else { return .nothing }
    return source.offer(origin: field.origin)
  }

  func forgetCodeField() {
    codeWatch?.cancel()
    codeWatch = nil
    codeFill?.cancel()
    codeFill = nil
    codeFieldAside = false
    if state.codeField != nil { state.codeField = nil }
  }

  func watchForCodes() {
    guard let codes = session?.codes, codes.source.state.offers, webView != nil,
      let origin = AuthenticatorSite.origin(of: pageURL?.absoluteString), codes.source.offer(origin: origin) != .nothing
    else { return forgetCodeField() }
    guard codeWatch == nil else { return }
    let document = loginArmed.document
    codeWatch = Task { [weak self] in
      await Self.listen(origin: origin, script: codes.script) { [weak self] in
        guard let self, !Task.isCancelled, self.loginArmed.document == document else { return nil }
        return self
      }
      guard let self, !Task.isCancelled, self.loginArmed.document == document else { return }
      self.codeWatch = nil
      self.state.codeField = nil
    }
  }

  private static func listen(origin: String, script: String, tab: () -> WebTab?) async {
    var failed = 0
    var first = true
    while failed < CodeFieldScripts.tries {
      guard let webView = tab()?.webView else { return }
      let answer = try? await webView.callAsyncJavaScript(
        CodeFieldScripts.wait(script, first: first), arguments: [:], in: nil, contentWorld: PageCodes.world)
      guard let shown = tab() else { return }
      guard let report = CodeFieldReport.parse(answer, origin: origin) else {
        failed += 1
        first = true
        try? await Task.sleep(for: CodeFieldScripts.tryAgain)
        continue
      }
      failed = 0
      first = false
      switch report {
      case .idle: break
      case .gone:
        shown.codeFieldAside = false
        shown.state.codeField = nil
      case .filled: shown.state.codeField = nil
      case .empty:
        if !shown.codeFieldAside, shown.codeOrigin == origin { shown.state.codeField = CodeField(origin: origin, remembersSites: !shown.isPrivate) }
      }
    }
  }

  public func dismissCodeOffer() {
    codeFieldAside = true
    state.codeField = nil
  }

  public func openAuthenticator() {
    session?.model?.send(.present(.authenticator))
  }

  public func unlockCodes() {
    guard let source = session?.codes?.source else { return }
    guard source.state.opensWith != nil else { return openAuthenticator() }
    Task { [weak self] in
      do throws(AuthenticatorProblem) {
        try await source.unlockWithDevice()
        guard case .accounts(let matches) = self?.codeOffer, matches.count == 1, let only = matches.first, only.sure else { return }
        self?.fillCode(only)
      } catch {
        if error != .cancelled { self?.openAuthenticator() }
      }
    }
  }

  public func fillCode(_ match: AuthenticatorMatch) {
    guard codeFill == nil, let field = state.codeField, let source = session?.codes?.source else { return }
    let document = loginArmed.document
    codeFill = Task { [weak self] in
      do throws(AuthenticatorProblem) {
        try await self?.put(match, in: field, document: document, from: source)
        _ = self?.session?.haptics?.play(.success)
      } catch {
        if let words = CodeOfferCopy.toast(error) {
          self?.session?.model?.toasts.show(Toast(key: "code-fill", title: words, tone: .warning, outcome: .error))
        }
      }
      self?.codeFill = nil
    }
  }

  private func isStill(_ field: CodeField, document: Int) -> Bool {
    loginArmed.document == document && codeOrigin == field.origin
  }

  private func put(_ match: AuthenticatorMatch, in field: CodeField, document: Int, from source: any AuthenticatorCodes) async throws(AuthenticatorProblem) {
    guard var code = source.code(match.id, at: .now) else { throw .locked }
    if code.remaining <= CodeFieldScripts.freshEnough {
      do { try await Task.sleep(for: .seconds(code.remaining)) } catch { throw .cancelled }
      guard let next = source.code(match.id, at: .now) else { throw .locked }
      code = next
    }
    guard isStill(field, document: document), let webView,
      case .accounts(let matches) = source.offer(origin: field.origin), matches.contains(where: { $0.id == match.id })
    else { throw .pageChanged }
    let answer = try? await webView.callAsyncJavaScript(
      CodeFieldScripts.fill, arguments: ["code": code.text, "origin": field.origin], in: nil, contentWorld: PageCodes.world)
    source.touch()
    switch CodeFillAnswer.read(answer as? String, pageChanged: !isStill(field, document: document)) {
    case .filled: state.codeField = nil
    case .pageChanged: throw .pageChanged
    case .refused:
      source.copy(code.text)
      throw .couldNotFill
    }
    if !match.sure, field.remembersSites { try? await source.rememberSite(match.id, origin: field.origin) }
  }
}
#endif
