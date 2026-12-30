#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

extension AuthenticatorSettingsLink {
  public static let authenticator = AuthenticatorSettingsLink { AnyView(AuthenticatorSettingsPage()) }
}

private struct AuthenticatorSettingsPage: View {
  @Environment(\.authenticator) private var source

  var body: some View {
    if let source {
      AuthenticatorSettings(source: source, showsCodes: true)
    } else {
      ContentUnavailableView(AuthenticatorCopy.title, systemImage: "lock.shield")
    }
  }
}

struct AuthenticatorSettings: View {
  let source: any AuthenticatorSource
  let showsCodes: Bool
  @State private var sheet: AuthenticatorSheet?
  @State private var work = AuthenticatorWork()

  private var isOpen: Bool { source.state.phase == .open }
  private var isMade: Bool { isOpen || source.state.phase == .locked }

  var body: some View {
    Form {
      if showsCodes {
        Section {
          NavigationLink {
            AuthenticatorHome(source: source, origin: nil)
          } label: {
            AuthenticatorRow(title: entryTitle, systemImage: isMade ? "lock.shield.fill" : "plus", tint: SettingsTint.green)
          }
        } footer: {
          Text("Gaz can make the codes sites ask for when you sign in, encrypted with a password only you know.").textRole(.tiny)
        }
      }
      if isMade {
        locking
        sites
        otherApps
        moving
        secrets
      }
    }
    .toggleStyle(SwitchToggleStyle(tint: ColorRoles.settingsSwitchTint))
    .task { await source.recheck() }
    .authenticatorSheet($sheet, source: source)
  }

  private var entryTitle: String {
    switch source.state.phase {
    case .open: String(localized: "Show Codes")
    case .locked: String(localized: "Unlock to Show Codes")
    case .missing: String(localized: "Set Up Authenticator")
    case .loading, .damaged, .tooNew: AuthenticatorCopy.title
    }
  }

  private var locking: some View {
    Section {
      if let device = source.state.device {
        Toggle(isOn: Binding(get: { device.state == .on }, set: { on in change { () async throws(AuthenticatorProblem) in try await source.useDevice(on) } })) {
          AuthenticatorRow(
            title: String(localized: "Unlock with \(device.biometry.name)"),
            detail: device.state == .changed ? AuthenticatorCopy.text(.deviceChanged, biometry: device.biometry) : String(localized: "Your password always works too."),
            systemImage: device.biometry.systemImage, tint: SettingsTint.green)
        }
        .disabled(!isOpen || work.isBusy)
      }
      Picker(selection: Binding(get: { source.state.lockDelay }, set: { delay in change { () async throws(AuthenticatorProblem) in try await source.setLockDelay(delay) } })) {
        ForEach(AuthenticatorLockDelay.allCases, id: \.self) { Text($0.title).tag($0) }
      } label: {
        AuthenticatorRow(title: String(localized: "Lock After"), systemImage: "timer", tint: SettingsTint.orange)
      }
      .pickerStyle(.menu)
      .tint(SemanticColor.supporting.color)
      .disabled(!isOpen || work.isBusy)
    } footer: {
      VStack(alignment: .leading, spacing: Spacing.tight) {
        ProblemText(problem: work.problem, biometry: source.state.device?.biometry)
        Text(isOpen ? String(localized: "The codes also lock when you leave Gaz.") : String(localized: "Unlock the authenticator to change these.")).textRole(.tiny)
      }
    }
  }

  private var sites: some View {
    Section {
      Toggle(isOn: Binding(get: { source.state.offers }, set: { on in change { () async throws(AuthenticatorProblem) in try await source.setOffers(on) } })) {
        AuthenticatorRow(title: String(localized: "Offer Codes on Websites"), systemImage: "text.cursor")
      }
      .disabled(work.isBusy)
      if let syncs = source.state.syncs {
        Toggle(isOn: Binding(get: { syncs }, set: { source.setSyncs($0) })) {
          AuthenticatorRow(title: String(localized: "Sync Codes"), systemImage: "arrow.triangle.2.circlepath")
        }
      }
    } footer: {
      Text("When a site asks for a code, Gaz offers it. One tap fills it in. Codes sync encrypted, so only your authenticator password opens them.").textRole(.tiny)
    }
  }

  private var otherApps: some View {
    Section {
      Button { Task { await source.fillOtherApps() } } label: {
        AuthenticatorRow(
          title: String(localized: "Fill Codes in Other Apps"), detail: source.state.fillsOtherApps == true ? String(localized: "On") : String(localized: "Off"),
          systemImage: "apps.iphone")
      }
      Button { Task { await source.chooseForSetup() } } label: {
        AuthenticatorRow(title: String(localized: "Set Up New Codes in Gaz"), systemImage: "qrcode")
      }
    } footer: {
      Text("Other apps and Safari can then offer your codes, and QR codes you scan with Camera can open here. For the second one, choose Gaz under Set Up Codes In.").textRole(.tiny)
    }
    .buttonStyle(.ardiaRow)
  }

  private var moving: some View {
    Section {
      if source.state.other != nil {
        row(String(localized: "Combine with Another Device"), "arrow.trianglehead.merge", .combine)
      }
      row(String(localized: "Import from Another App"), "square.and.arrow.down.fill", .importing)
      row(String(localized: "Export Codes"), "square.and.arrow.up.fill", .export)
    }
    .disabled(!isOpen)
  }

  private var secrets: some View {
    Group {
      Section {
        row(String(localized: "Change Password"), "key.fill", .changePassword)
        row(String(localized: "New Recovery Key"), "lifepreserver.fill", .newRecoveryKey)
      } footer: {
        Text("The recovery key is the only way back in if you forget your password. A new one replaces the old one.").textRole(.tiny)
      }
      .disabled(!isOpen)
      Section {
        row(String(localized: "Delete All Codes"), "trash.fill", .erase, tint: SettingsTint.red)
      }
    }
  }

  private func row(_ title: String, _ systemImage: String, _ opens: AuthenticatorSheet, tint: RGB = SettingsTint.blue) -> some View {
    Button { sheet = opens } label: { AuthenticatorRow(title: title, systemImage: systemImage, tint: tint) }
      .buttonStyle(.ardiaRow)
  }

  private func change(_ change: @escaping () async throws(AuthenticatorProblem) -> Void) {
    Task { await work.run(change) }
  }
}
#endif
