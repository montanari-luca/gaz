#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

nonisolated enum AuthenticatorSheet: Hashable, Identifiable {
  case recovery(String)
  case add
  case scan
  case importing
  case reading(AuthenticatorArrival)
  case edit(AuthenticatorAccount)
  case export
  case changePassword
  case newRecoveryKey
  case forgot
  case startOver
  case combine
  case erase

  var id: Self { self }

  var needsOpen: Bool {
    switch self {
    case .recovery, .forgot, .startOver, .erase: false
    default: true
    }
  }
}

extension View {
  func authenticatorSheet(_ sheet: Binding<AuthenticatorSheet?>, source: any AuthenticatorSource, closed: @escaping () -> Void = {}) -> some View {
    self
      .sheet(item: sheet, onDismiss: closed) { shown in
        AuthenticatorSheetView(sheet: shown, source: source) { sheet.wrappedValue = $0 }
          .tint(nil)
      }
      .onChange(of: source.state.phase) { _, phase in
        if phase != .open, sheet.wrappedValue?.needsOpen == true { sheet.wrappedValue = nil }
      }
  }
}

private struct AuthenticatorSheetView: View {
  let sheet: AuthenticatorSheet
  let source: any AuthenticatorSource
  let show: (AuthenticatorSheet?) -> Void

  var body: some View {
    switch sheet {
    case .recovery(let key): RecoveryKeySheet(source: source, key: key) { show(nil) }
    case .add: AddAccountSheet(source: source, scan: { show(.scan) }) { show(nil) }
    case .scan: ImportSheet(source: source, startsScanning: true) { show(nil) }
    case .importing: ImportSheet(source: source, startsScanning: false) { show(nil) }
    case .reading(let arrival): ImportSheet(source: source, startsScanning: false, arrival: arrival) { show(nil) }
    case .edit(let account): EditAccountSheet(source: source, account: account) { show(nil) }
    case .export: ExportSheet(source: source) { show(nil) }
    case .changePassword:
      SheetPage(title: String(localized: "Change Password")) {
        SecretForm(
          fields: [.current, .new, .newAgain], action: String(localized: "Change Password"), footer: String(localized: "Your recovery key stays the same."),
          submit: { texts async throws(AuthenticatorProblem) in
            try await source.changePassword(from: texts[0], to: texts[1])
            show(nil)
          }
        ) {}
      }
    case .newRecoveryKey:
      SheetPage(title: String(localized: "New Recovery Key")) {
        SecretForm(
          fields: [.own], action: String(localized: "Make a New Key"), footer: String(localized: "Your old recovery key stops working."),
          submit: { texts async throws(AuthenticatorProblem) in show(.recovery(try await source.newRecoveryKey(password: texts[0]))) }
        ) {}
      }
    case .forgot: ForgotSheet(source: source, startOver: { show(.startOver) }) { show(nil) }
    case .startOver: StartOverSheet(source: source) { show(nil) }
    case .combine: CombineSheet(source: source) { show(nil) }
    case .erase:
      SheetPage(title: String(localized: "Delete All Codes")) {
        SecretForm(
          fields: [.own], action: String(localized: "Delete Everything"), role: .destructive,
          submit: { texts async throws(AuthenticatorProblem) in
            try await source.erase(password: texts[0])
            show(nil)
          }
        ) {
          AuthenticatorIntro(title: String(localized: "Delete All Codes?"), detail: AuthenticatorCopy.eraseDetail, systemImage: "trash.fill", tint: SettingsTint.red)
        }
      }
    }
  }
}

private struct RecoveryKeySheet: View {
  let source: any AuthenticatorSource
  let key: String
  let done: () -> Void
  @State private var saved = false
  @State private var copied = false
  @State private var work = AuthenticatorWork()
  @Environment(\.haptics) private var haptics

  var body: some View {
    let device = source.state.device
    SheetPage(title: String(localized: "Recovery Key"), canClose: false) {
      Form {
        AuthenticatorIntro(title: String(localized: "Save Your Recovery Key"), detail: AuthenticatorCopy.recoveryKey, systemImage: "key.fill", tint: SettingsTint.orange)
        Section {
          Text(key)
            .font(.system(.body, design: .monospaced))
            .textSelection(.enabled)
            .privacySensitive()
            .frame(maxWidth: .infinity)
            .multilineTextAlignment(.center)
          Button(copied ? String(localized: "Copied") : String(localized: "Copy"), systemImage: copied ? "checkmark" : "doc.on.doc") {
            source.copy(key)
            haptics?.play(.success)
            copied = true
          }
          .buttonStyle(.ardiaRow)
          .foregroundStyle(SemanticColor.accent.scheme.style)
          .frame(minHeight: HitTarget.minimum)
        } footer: {
          Text("A copied key is cleared after 30 seconds.").textRole(.tiny)
        }
        if let device, device.state != .on, source.state.phase == .open {
          Section {
            Button {
              Task { await work.run { () async throws(AuthenticatorProblem) in try await source.useDevice(true) } }
            } label: {
              AuthenticatorRow(
                title: String(localized: "Turn On \(device.biometry.name)"), detail: String(localized: "Your password always works too."),
                systemImage: device.biometry.systemImage, tint: SettingsTint.green)
            }
            .buttonStyle(.ardiaRow)
            .disabled(work.isBusy)
          } footer: {
            ProblemText(problem: work.problem, biometry: device.biometry)
          }
        }
        Section {
          Toggle(String(localized: "I saved it somewhere safe"), isOn: $saved).tint(ColorRoles.settingsSwitchTint)
          Button(String(localized: "Continue"), action: done)
            .buttonStyle(.ardia(.primary, fullWidth: true))
            .disabled(!saved)
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
        }
      }
    }
  }
}

private struct ForgotSheet: View {
  let source: any AuthenticatorSource
  let startOver: () -> Void
  let done: () -> Void

  var body: some View {
    SheetPage(title: String(localized: "Set a New Password")) {
      SecretForm(
        fields: [.recovery, .new, .newAgain], action: String(localized: "Set Password"),
        submit: { texts async throws(AuthenticatorProblem) in
          try await source.recover(key: texts[0], password: texts[1])
          done()
        },
        header: {
          Section {
          } footer: {
            Text("Type the recovery key you saved when you set up the authenticator.").textRole(.supporting)
          }
        },
        extra: {
          Section {
            Button(String(localized: "No Recovery Key?"), action: startOver)
              .buttonStyle(.ardiaRow)
              .foregroundStyle(SemanticColor.accent.scheme.style)
              .frame(minHeight: HitTarget.minimum)
          }
        }
      )
    }
  }
}

private struct StartOverSheet: View {
  let source: any AuthenticatorSource
  let done: () -> Void
  @State private var understood = false
  @State private var work = AuthenticatorWork()

  var body: some View {
    SheetPage(title: String(localized: "Start Over")) {
      Form {
        AuthenticatorIntro(title: String(localized: "Delete Codes and Start Over?"), detail: AuthenticatorCopy.noWayBack, systemImage: "trash.fill", tint: SettingsTint.red)
        Section {
          Toggle(String(localized: "I understand my saved codes are gone for good"), isOn: $understood).tint(ColorRoles.settingsSwitchTint)
          Button(String(localized: "Delete and Start Over"), role: .destructive) {
            Task { if await work.run({ () async throws(AuthenticatorProblem) in try await source.startOver() }) { done() } }
          }
          .buttonStyle(.ardia(.destructive, fullWidth: true))
          .loading(work.isBusy)
          .disabled(!understood)
          .listRowInsets(EdgeInsets())
          .listRowBackground(Color.clear)
        } footer: {
          ProblemText(problem: work.problem)
        }
      }
    }
  }
}

private struct CombineSheet: View {
  let source: any AuthenticatorSource
  let done: () -> Void
  @State private var work = AuthenticatorWork()
  @State private var asksToLeaveOut = false

  var body: some View {
    let other = source.state.other
    SheetPage(title: String(localized: "Combine Codes")) {
      SecretForm(
        fields: [.otherDevice], action: String(localized: "Combine Codes"),
        submit: { texts async throws(AuthenticatorProblem) in
          _ = try await source.combine(password: texts[0])
          done()
        },
        header: {
          AuthenticatorIntro(
            title: String(localized: "Another Device Has Its Own Authenticator"),
            detail: other.map { AuthenticatorCopy.other($0) + " " + AuthenticatorCopy.afterCombining($0) } ?? "", systemImage: "arrow.trianglehead.merge",
            tint: SettingsTint.orange)
        },
        extra: {
          Section {
            Button(String(localized: "Leave the Other Codes Out")) { asksToLeaveOut = true }
              .buttonStyle(.ardiaRow)
              .foregroundStyle(SemanticColor.destructive.scheme.style)
              .frame(minHeight: HitTarget.minimum)
              .disabled(work.isBusy)
          } footer: {
            ProblemText(problem: work.problem)
          }
        }
      )
    }
    .asks {
      $0.alert(String(localized: "Leave the other codes out of Gaz Sync?"), isPresented: $asksToLeaveOut) {
        Button(String(localized: "Cancel"), role: .cancel) {}
        Button(String(localized: "Leave Out"), role: .destructive) {
          Task { if await work.run({ () async throws(AuthenticatorProblem) in try await source.leaveOtherOut() }) { done() } }
        }
      } message: {
        Text("Gaz deletes them from your sync folder. A device that still has them keeps them, and you can combine them there.")
      }
    }
  }
}
#endif
