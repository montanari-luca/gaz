#if os(iOS)
import ArdiaDesign
import SwiftUI

struct SyncRelayPage: View {
  let services: any SettingsServices
  @Binding var path: [SettingsPage]
  @Environment(\.settingsActions) private var actions
  @State private var typed = ""

  private var sync: SyncSummary { services.sync }
  private var progress: ConnectProgress { services.connect }
  private var problem: String? { progress.relay.problem ?? (progress.phraseAdded && progress.relay.name != nil ? progress.folderProblem : nil) }
  private var isBusy: Bool { progress.isConnecting || progress.relay.isAsking }

  var body: some View {
    Form {
      if let relay = sync.relayName, sync.isEnabled { current(relay) }
      if progress.relay.isAsking {
        asking
      } else {
        name
      }
    }
    .settingsChrome(SettingsPage.syncRelay.title)
    .leavesOnceConnected(services, path: $path)
    .interactiveDismissDisabled(progress.isConnecting)
    .navigationBarBackButtonHidden(progress.isConnecting)
    .sensoryFeedback(.success, trigger: progress.relay.code) { _, code in code != nil }
    .onDisappear { if progress.relay.isAsking || progress.relay.problem != nil { actions.run(.stopJoining) } }
  }

  private func current(_ relay: String) -> some View {
    Section {
      LabeledContent(String(localized: "Relay"), value: relay)
      LabeledContent(String(localized: "Status"), value: sync.statusText)
      SettingsActionRow(title: String(localized: "Use a Folder Instead…"), systemImage: "folder.fill") { actions.run(.chooseFolder) }
        .disabled(isBusy)
    } footer: {
      Text(progress.folderProblem ?? String(localized: "Your devices sync through your own Cloudflare relay. Everything is encrypted before it leaves this iPhone."))
        .textRole(.tiny)
    }
  }

  private var name: some View {
    Section {
      TextField(String(localized: "Relay Name"), text: $typed)
        .keyboardType(.URL)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .submitLabel(.go)
        .onSubmit(connect)
        .disabled(isBusy)
      SettingsActionRow(title: progress.isConnecting ? String(localized: "Connecting…") : String(localized: "Connect"), isBusy: progress.isConnecting, action: connect)
        .disabled(isBusy || typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    } header: {
      if sync.relayName != nil { Text("Use Another Relay") }
    } footer: {
      if let problem {
        Text(problem)
          .textRole(.tiny)
          .foregroundStyle(SemanticColor.destructive.scheme.style)
      } else {
        Text("Your computer shows the relay name in Settings › General › Sync › Connect Another Device.")
          .textRole(.tiny)
      }
    }
  }

  private var asking: some View {
    Section {
      VStack(spacing: Spacing.small) {
        if let code = progress.relay.code {
          Text(SettingsCopy.grouped(code))
            .font(.system(.largeTitle, design: .rounded, weight: .semibold))
            .monospacedDigit()
            .minimumScaleFactor(0.5)
            .lineLimit(1)
            .accessibilityLabel(Text(code.map(String.init).joined(separator: " ")))
          Text("Check that your computer shows this number next to this iPhone’s name, then choose Approve there.")
            .textRole(.supporting)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
            .multilineTextAlignment(.center)
        } else {
          ProgressView()
          Text("Keep Connect Another Device open on your computer.")
            .textRole(.supporting)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
            .multilineTextAlignment(.center)
        }
      }
      .frame(maxWidth: .infinity)
      .padding(.vertical, Spacing.small)
      SettingsActionRow(title: String(localized: "Cancel")) { actions.run(.stopJoining) }
    }
  }

  private func connect() {
    guard !isBusy else { return }
    actions.run(.useRelay(typed))
  }
}

private struct LeavesOnceConnected: ViewModifier {
  let services: any SettingsServices
  @Binding var path: [SettingsPage]

  func body(content: Content) -> some View {
    content.onChange(of: services.connect.isConnecting) { wasConnecting, isConnecting in
      let progress = services.connect
      let isDone = services.sync.isEnabled && progress.folderProblem == nil && progress.relay.problem == nil && !progress.phraseAdded
      if wasConnecting, !isConnecting, isDone, let sync = path.firstIndex(of: .sync) { path.removeSubrange((sync + 1)...) }
    }
  }
}

extension View {
  func leavesOnceConnected(_ services: any SettingsServices, path: Binding<[SettingsPage]>) -> some View {
    modifier(LeavesOnceConnected(services: services, path: path))
  }
}
#endif
