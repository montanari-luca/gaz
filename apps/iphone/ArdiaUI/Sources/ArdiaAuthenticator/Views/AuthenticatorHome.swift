#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct AuthenticatorRoot: View {
  @Environment(AppModel.self) private var model
  @Environment(\.authenticator) private var source

  public init() {}

  public var body: some View {
    NavigationStack {
      Group {
        if let source {
          AuthenticatorHome(
            source: source, origin: AuthenticatorSite.origin(of: model.pageMenuContext?.url), hasArrival: model.codesArrival != nil,
            takeArrival: model.takeCodesArrival)
        } else {
          ContentUnavailableView(AuthenticatorCopy.title, systemImage: "lock.shield")
        }
      }
      .toolbar {
        ToolbarItem(placement: .confirmationAction) { Button(String(localized: "Done")) { model.send(.dismissSheet) }.fontWeight(.semibold) }
      }
    }
    .onDisappear { _ = model.takeCodesArrival() }
  }
}

struct AuthenticatorHome: View {
  let source: any AuthenticatorSource
  let origin: String?
  var hasArrival = false
  var takeArrival: () -> AuthenticatorArrival? = { nil }
  @State private var sheet: AuthenticatorSheet?
  @State private var hasOpened = false
  @State private var showsSettings = false

  var body: some View {
    Group {
      switch source.state.phase {
      case .loading: LoadingIndicator(.spinner, tint: SemanticColor.supporting.color).frame(maxWidth: .infinity, maxHeight: .infinity)
      case .missing: SetupPage(source: source) { sheet = .recovery($0) }
      case .damaged: DamagedPage { sheet = .startOver }
      case .tooNew:
        ContentUnavailableView(
          String(localized: "Update Gaz to Open Your Codes"), systemImage: "arrow.down.app", description: Text("A newer version of Gaz saved your codes."))
      case .locked: UnlockPage(source: source, asksAtOnce: !hasOpened) { sheet = .forgot }
      case .open: CodesPage(source: source, origin: origin, sheet: $sheet) { showsSettings = true }
      }
    }
    .background { Color(.systemGroupedBackground).ignoresSafeArea() }
    .navigationTitle(AuthenticatorCopy.title)
    .navigationBarTitleDisplayMode(.inline)
    .navigationDestination(isPresented: $showsSettings) {
      AuthenticatorSettings(source: source, showsCodes: false).navigationTitle(AuthenticatorCopy.title)
    }
    .task { await source.recheck() }
    .authenticatorSheet($sheet, source: source, closed: readArrival)
    .onChange(of: source.state.phase, initial: true) { _, phase in
      if phase == .open { hasOpened = true } else { showsSettings = false }
      readArrival()
    }
    .onChange(of: hasArrival) { readArrival() }
  }

  private func readArrival() {
    guard hasArrival else { return }
    showsSettings = false
    guard sheet == nil, source.state.phase == .open, let arrival = takeArrival() else { return }
    sheet = .reading(arrival)
  }
}

private struct SetupPage: View {
  let source: any AuthenticatorSource
  let made: (String) -> Void

  var body: some View {
    SecretForm(
      fields: [.password, .passwordAgain], action: String(localized: "Set Up Authenticator"), footer: AuthenticatorCopy.ownPassword,
      submit: { texts async throws(AuthenticatorProblem) in made(try await source.create(password: texts[0])) }
    ) {
      AuthenticatorIntro(title: String(localized: "Two-Factor Codes in Gaz"), detail: AuthenticatorCopy.makePassword)
    }
  }
}

private struct UnlockPage: View {
  let source: any AuthenticatorSource
  let asksAtOnce: Bool
  let forgot: () -> Void
  @State private var work = AuthenticatorWork()

  var body: some View {
    let device = source.state.device
    SecretForm(
      fields: [.own], action: String(localized: "Unlock"),
      footer: device?.state == .changed ? AuthenticatorCopy.text(.deviceChanged, biometry: device?.biometry) : nil, biometry: device?.biometry,
      submit: { texts async throws(AuthenticatorProblem) in try await source.unlock(password: texts[0]) },
      header: {
        AuthenticatorIntro(title: String(localized: "Authenticator Is Locked"), detail: String(localized: "Unlock to see, add or change your codes."), systemImage: "lock.fill")
      },
      extra: {
        Section {
          if let biometry = source.state.opensWith {
            Button { Task { await openWithDevice() } } label: {
              AuthenticatorRow(title: String(localized: "Unlock with \(biometry.name)"), systemImage: biometry.systemImage, tint: SettingsTint.green)
            }
            .buttonStyle(.ardiaRow)
            .disabled(work.isBusy)
          }
          Button(String(localized: "Forgot Password?"), action: forgot)
            .buttonStyle(.ardiaRow)
            .foregroundStyle(SemanticColor.accent.scheme.style)
            .frame(minHeight: HitTarget.minimum)
        } footer: {
          ProblemText(problem: work.problem, biometry: device?.biometry)
        }
      }
    )
    .task {
      guard asksAtOnce else { return }
      await source.recheck()
      if source.state.phase == .locked, source.state.opensWith != nil { await openWithDevice() }
    }
  }

  private func openWithDevice() async {
    await work.run { () async throws(AuthenticatorProblem) in try await source.unlockWithDevice() }
  }
}

private struct DamagedPage: View {
  let startOver: () -> Void

  var body: some View {
    ContentUnavailableView {
      Label(String(localized: "Gaz Can’t Read Your Codes"), systemImage: "exclamationmark.lock")
    } description: {
      Text("The file that holds them is damaged. Put it back from a backup of your iPhone, or start over.")
    } actions: {
      Button(String(localized: "Start Over…"), action: startOver).buttonStyle(.ardia(.secondary))
    }
  }
}
#endif
