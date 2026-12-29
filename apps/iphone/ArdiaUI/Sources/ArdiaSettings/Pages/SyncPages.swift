#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct SyncPage: View {
  let services: any SettingsServices
  @Binding var path: [SettingsPage]
  @Environment(\.settingsActions) private var actions
  @Environment(\.haptics) private var haptics
  @State private var confirmingStop = false
  @State private var name: String?
  @State private var nameTask: Task<Void, Never>?
  @State private var editing: PageToOpenLater?
  @State private var isSending = false
  @State private var isListingDevices = false
  @Environment(\.parcelDesk) private var parcelDesk
  @Environment(\.deviceTabsDesk) private var deviceTabsDesk
  @State private var changeFailed = false

  private var sync: SyncSummary { services.sync }
  private var off: Bool { !sync.isEnabled && sync.attention == .none }

  var body: some View {
    Form {
      SettingsHeroView(title: SettingsPage.sync.title, subtitle: SettingsCopy.syncHero(sync), systemImage: "macbook.and.iphone", tint: SettingsTint.blue) {
        if off {
          Button { path.append(.syncConnect) } label: {
            Text(SettingsPage.syncConnect.title)
              .textRole(.label)
              .lineLimit(nil)
              .multilineTextAlignment(.center)
              .fixedSize(horizontal: false, vertical: true)
              .frame(maxWidth: .infinity)
          }
          .buttonStyle(.ardia(.primary, fullWidth: true))
          .padding(.top, Spacing.tight)
        } else if sync.isEnabled && sync.attention != .reset {
          Button {
            Task { await syncNow() }
          } label: {
            Label(services.isBusy.contains(.syncing) ? String(localized: "Syncing…") : String(localized: "Sync Now"), systemImage: "arrow.triangle.2.circlepath")
              .textRole(.label)
          }
          .buttonStyle(.ardia(.secondary))
          .loading(services.isBusy.contains(.syncing))
          .padding(.top, Spacing.tight)
        }
      }
      if sync.passwordsLeftOnPhone {
        Section {
          SettingsActionRow(title: String(localized: "Remove Passwords"), systemImage: "trash.fill", role: .destructive) { actions.run(.removePasswordsFromPhone) }
        } header: {
          Text("Passwords Are Still on This iPhone")
        } footer: {
          Text("Gaz couldn’t remove your Mac’s passwords from this iPhone. Try again.")
            .textRole(.tiny)
        }
      }
      if off { whatYouGet }
      switch sync.attention {
      case .folder:
        Section {
          SettingsActionRow(title: String(localized: "Choose Folder…"), systemImage: "folder.fill") { actions.run(.chooseFolder) }
        } footer: {
          Text("Choose the Gaz Sync folder again.")
            .textRole(.tiny)
        }
      case .relay:
        Section {
          SettingsPageLink(page: .syncConnect, title: String(localized: "Connect Again"))
        } footer: {
          Text("Show the code on your computer again, then scan it. Your tabs stay on this iPhone.")
            .textRole(.tiny)
        }
      case .phrase:
        Section {
          SettingsPageLink(page: .syncConnect, title: SettingsCopy.enterRecoveryPhrase)
        }
      case .reset:
        Section {
          SettingsPageLink(page: .syncConnect, title: String(localized: "Connect Again"))
        } footer: {
          Text("Your tabs stay on this iPhone.")
            .textRole(.tiny)
        }
      case .none, .stalled:
        EmptyView()
      }
      if sync.isEnabled && sync.attention != .reset { connected }
    }
    .settingsChrome(SettingsPage.sync.title, hero: true)
    .refreshable { if sync.isEnabled { await syncNow() } }
    .onDisappear { saveName() }
  }

  private var whatYouGet: some View {
    Section {
      feature("macbook", String(localized: "Your Computer’s Tabs"))
      feature("pin.fill", String(localized: "Pinned Tabs and Spaces"))
      feature("paperplane.fill", String(localized: "Send Tabs Both Ways"))
      feature("clock.arrow.circlepath", String(localized: "History and Bookmarks"))
    } header: {
      Text("What You Get")
    } footer: {
      Text("End-to-end encrypted in your iCloud Drive or on your own relay.")
        .textRole(.tiny)
    }
  }

  private func feature(_ systemImage: String, _ title: String) -> some View {
    TileLabel(title: title, systemImage: systemImage, tint: SettingsTint.blue)
  }

  @ViewBuilder
  private var connected: some View {
    if !sync.devices.isEmpty {
      Section(String(localized: "Devices")) {
        ForEach(sync.devices) { device in
          HStack(spacing: Spacing.small) {
            TileLabel(title: device.name, systemImage: device.systemImage, tint: SettingsTint.neutral)
              .lineLimit(1)
            Spacer(minLength: Spacing.small)
            if let seen = device.lastSeen {
              Text(seen)
                .foregroundStyle(SemanticColor.supporting.scheme.style)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
            }
          }
        }
      }
    }
    sendToDevice
    yourDevices
    continueFromDevices
    scheduledPages
    Section {
      TextField(String(localized: "Name"), text: Binding(get: { name ?? sync.deviceName }, set: { typed in
        name = typed
        nameTask?.cancel()
        nameTask = Task {
          try? await Task.sleep(for: .milliseconds(600))
          guard !Task.isCancelled else { return }
          saveName()
        }
      }))
      .textInputAutocapitalization(.words)
      .submitLabel(.done)
      .onSubmit(saveName)
      if let relay = sync.relayName {
        SettingsPageLink(page: .syncRelay, value: relay)
      } else {
        Button { actions.run(.chooseFolder) } label: {
          LabeledContent {
            Text(sync.folderName ?? String(localized: "Gaz Sync"))
              .foregroundStyle(SemanticColor.supporting.scheme.style)
          } label: {
            TileLabel(title: String(localized: "Folder"), systemImage: "folder.fill", tint: SettingsTint.blue)
              .foregroundStyle(SemanticColor.text.scheme.style)
          }
          .contentShape(.rect)
        }
        .buttonStyle(.ardiaRow)
        SettingsPageLink(page: .syncRelay, title: String(localized: "Use a Relay"))
      }
    } header: {
      Text("This iPhone")
    } footer: {
      Text("Shown on your computer. Encrypted so only your devices can read it.")
        .textRole(.tiny)
    }
    Section {
      SettingsActionRow(title: String(localized: "Stop Syncing…"), systemImage: "stop.circle.fill", isBusy: services.isBusy.contains(.stopping), role: .destructive) { confirmingStop = true }
        .asks {
          $0.confirmationDialog(String(localized: "Stop Syncing This Device?"), isPresented: $confirmingStop, titleVisibility: .visible) {
            Button(String(localized: "Stop Syncing"), role: .destructive) { actions.run(.stopSyncing) }
          } message: {
            Text("To sync again, you’ll need your computer’s code or your recovery phrase.")
          }
        }
    } footer: {
      Text("This iPhone stops syncing. Its tabs stay here.")
        .textRole(.tiny)
    }
  }

  @ViewBuilder
  private var sendToDevice: some View {
    if let parcelDesk, parcelDesk.sendOffer != nil || !parcelDesk.parcelItems.isEmpty {
      Section {
        SettingsActionRow(title: String(localized: "Send Text or File…"), systemImage: "paperplane.fill") { isSending = true }
          .sheet(isPresented: $isSending) { SendSheet(desk: parcelDesk) }
      } footer: {
        Text("What you receive is listed there for 7 days. Files go to Downloads.")
          .textRole(.tiny)
      }
    }
  }

  @ViewBuilder
  private var yourDevices: some View {
    if let deviceTabsDesk, !deviceTabsDesk.deviceTabs.isEmpty {
      Section {
        SettingsActionRow(title: String(localized: "Your Devices…"), systemImage: "macbook.and.iphone") { isListingDevices = true }
          .sheet(isPresented: $isListingDevices) { DeviceTabsSheet(desk: deviceTabsDesk) }
      } footer: {
        Text("Bring the tabs open on another device here, or close one there.")
          .textRole(.tiny)
      }
    }
  }

  private var continueFromDevices: some View {
    Section {
      SettingToggle(.continueFromDevices, isOn: Binding(
        get: { services.continuesFromDevices },
        set: { services.setBool(.continueFromDevices, $0) }))
    } footer: {
      Text("Offers the page you just used on another device, and tells your devices when you last used this one.")
        .textRole(.tiny)
    }
  }

  @ViewBuilder
  private var scheduledPages: some View {
    if !sync.scheduled.isEmpty {
      Section {
        ForEach(sync.scheduled) { page in
          Button { editing = page } label: {
            TileLabel(
              title: OpenLater.label(url: page.url, title: page.title), systemImage: "clock.fill", tint: SettingsTint.orange,
              detail: "\(OpenLater.when(page.opens)) · \(page.place.label)")
              .foregroundStyle(SemanticColor.text.scheme.style)
              .contentShape(.rect)
          }
          .buttonStyle(.ardiaRow)
          .swipeActions {
            Button(String(localized: "Cancel"), role: .destructive) { change(.cancelScheduledPage(page)) }
          }
        }
      } header: {
        Text("Scheduled Pages")
      } footer: {
        if changeFailed {
          Text("The scheduled page couldn’t be changed. Try again.")
            .textRole(.tiny)
            .foregroundStyle(SemanticColor.destructive.scheme.style)
        } else if services.notifications.access == .denied || !services.notifications.scheduled {
          Text("Notifications are off, so pages for this iPhone open when you open Gaz.")
            .textRole(.tiny)
        }
      }
      .sheet(item: $editing) { page in
        OpenLaterSheet(page: page, offer: sync.openLater ?? OpenLaterOffer()) {
          change(.saveScheduledPage($0))
        } cancelPage: {
          change(.cancelScheduledPage(page))
        }
      }
    }
  }

  private func change(_ command: SettingsCommand) {
    Task { changeFailed = await !actions.runAndWait(command) }
  }

  private func syncNow() async {
    let ok = await actions.runAndWait(.syncNow)
    _ = haptics?.play(ok ? .success : .error)
  }

  private func saveName() {
    nameTask?.cancel()
    guard let typed = name?.trimmingCharacters(in: .whitespacesAndNewlines), !typed.isEmpty, typed != sync.deviceName else { return }
    name = nil
    actions.run(.setDeviceName(typed))
  }
}

struct SyncConnectPage: View {
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let services: any SettingsServices
  @Binding var path: [SettingsPage]
  @Environment(\.settingsActions) private var actions
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @State private var scanning = SettingsDemo.argument("ArdiaSettingsScanner") != nil
  @State private var width: CGFloat = 0

  private var progress: ConnectProgress { services.connect }

  var body: some View {
    Form {
      SettingsHeroView(title: SettingsPage.syncConnect.title, subtitle: nil, systemImage: "macbook.and.iphone", tint: SettingsTint.blue) { EmptyView() }
      Section {
        SetupStep(number: 1, title: String(localized: "Show the Code on Your Computer"), detail: progress.phraseAdded ? SettingsCopy.macHint : progress.relay.problem ?? SettingsCopy.macHint, progress: progress.phraseAdded ? .done : .current) {
          if progress.phraseAdded {
            let layout = dynamicTypeSize.isAccessibilitySize
              ? AnyLayout(VStackLayout(alignment: .leading, spacing: Spacing.tight))
              : AnyLayout(HStackLayout(spacing: Spacing.tight))
            layout {
              Label(String(localized: "Recovery Phrase Added"), systemImage: "checkmark.circle.fill")
                .foregroundStyle(SemanticColor.success.scheme.style)
                .textRole(.supporting)
                .fontWeight(.medium)
                .frame(maxWidth: .infinity, alignment: .leading)
              Button(String(localized: "Change")) { path.append(.syncWords) }
                .buttonStyle(.ardia(.borderless))
                .fixedSize()
                .disabled(progress.isConnecting)
            }
          } else {
            let stacked = width - 102 < 380 * Typography.fontScale(for: dynamicTypeSize)
            let layout = stacked ? AnyLayout(VStackLayout(spacing: Spacing.tight)) : AnyLayout(HStackLayout(spacing: Spacing.tight))
            layout {
              Button { scanning = true } label: {
                Label(progress.isConnecting ? String(localized: "Connecting…") : String(localized: "Scan Code"), systemImage: "qrcode.viewfinder")
                  .lineLimit(nil)
              }
              .buttonStyle(.ardia(.primary, fullWidth: true))
              .loading(progress.isConnecting)
              Button { path.append(.syncWords) } label: {
                Label(SettingsCopy.enterRecoveryPhrase, systemImage: "character.cursor.ibeam")
                  .lineLimit(nil)
              }
              .buttonStyle(.ardia(.secondary, fullWidth: true))
              .disabled(progress.isConnecting)
            }
            relayNameButton
          }
        }
        SetupStep(number: 2, title: String(localized: "Choose Where Your Computer Syncs"), detail: progress.folderProblem ?? String(localized: "Choose the Gaz Sync folder, for example in iCloud Drive, or use your relay’s name."), progress: progress.phraseAdded ? .current : .upcoming) {
          if progress.phraseAdded {
            if progress.relay.name != nil {
              Button { actions.run(.retryRelay) } label: {
                Text(progress.isConnecting ? String(localized: "Connecting…") : String(localized: "Try Again"))
                  .lineLimit(nil)
              }
              .buttonStyle(.ardia(.primary, fullWidth: true))
              .loading(progress.isConnecting)
            }
            Button { actions.run(.chooseFolder) } label: {
              Text(progress.isConnecting && progress.relay.name == nil ? String(localized: "Connecting…") : String(localized: "Choose Folder…"))
                .lineLimit(nil)
            }
            .buttonStyle(.ardia(progress.relay.name == nil ? .primary : .secondary, fullWidth: true))
            .loading(progress.isConnecting && progress.relay.name == nil)
            .disabled(progress.isConnecting)
            relayNameButton
          }
        }
      } footer: {
        Text("Your recovery phrase stays in this iPhone’s Keychain.")
          .textRole(.tiny)
      }
    }
    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    .animation(reduceMotion ? nil : Motion.layout.animation, value: progress.phraseAdded)
    .settingsChrome(SettingsPage.syncConnect.title, hero: true)
    .leavesOnceConnected(services, path: $path)
    .interactiveDismissDisabled(progress.isConnecting)
    .navigationBarBackButtonHidden(progress.isConnecting)
    .fullScreenCover(isPresented: $scanning) {
      ScannerCover(state: services.scanner, enterPhrase: {
        scanning = false
        path.append(.syncWords)
      }, onCode: { code in
        Task {
          if await actions.runAndWait(.scannedCode(code)) { scanning = false }
        }
      })
    }
  }

  private var relayNameButton: some View {
    Button { path.append(.syncRelay) } label: {
      Text("Use Relay Name")
        .lineLimit(nil)
        .frame(maxWidth: .infinity)
    }
    .buttonStyle(.ardia(.borderless))
    .disabled(progress.isConnecting)
  }
}

struct PhrasePage: View {
  let services: any SettingsServices
  @Binding var path: [SettingsPage]
  @Environment(\.settingsActions) private var actions
  @State private var text = ""

  var body: some View {
    let status = services.checkPhrase(text)
    let footer = SettingsCopy.phraseFooter(status)
    Form {
      Section {
        TextField(String(localized: "Enter your 24-word recovery phrase"), text: $text, axis: .vertical)
          .lineLimit(5...10)
          .font(.system(.body, design: .monospaced))
          .keyboardType(.asciiCapable)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .privacySensitive()
      } header: {
        HStack {
          Text("Recovery Phrase")
          Spacer()
          Text(SettingsCopy.phraseCounter(status))
            .monospacedDigit()
            .foregroundStyle((status.wordCount > status.expectedWords ? SemanticColor.destructive : .supporting).scheme.style)
        }
      } footer: {
        Text(footer.text)
          .textRole(.tiny)
          .foregroundStyle((footer.isWarning ? SemanticColor.destructive : status.isValid ? .success : .supporting).scheme.style)
          .contentTransition(.opacity)
      }
      if text.isEmpty {
        Section {
          PasteButton(payloadType: String.self) { strings in
            if let first = strings.first { text = String(first.prefix(1024)) }
          }
        }
      }
    }
    .sensoryFeedback(.success, trigger: status.isValid) { _, valid in valid }
    .settingsChrome(SettingsPage.syncWords.title)
    .toolbar {
      ToolbarItem(placement: .confirmationAction) {
        Button(String(localized: "Use Phrase")) {
          actions.run(.usePhrase(text))
          text = ""
          if !path.isEmpty { path.removeLast() }
          if path.last != .syncConnect { path.append(.syncConnect) }
        }
        .disabled(!status.isValid || services.connect.isConnecting)
      }
    }
  }
}

struct ScannerCover: View {
  let reported: ScannerState
  let enterPhrase: () -> Void
  let onCode: (String) -> Void
  @Environment(\.dismiss) private var dismiss

  init(state: ScannerState, enterPhrase: @escaping () -> Void, onCode: @escaping (String) -> Void = { _ in }) {
    reported = state
    self.enterPhrase = enterPhrase
    self.onCode = onCode
  }

  private var state: ScannerState { PhraseScanner.state(reported: reported) }

  var body: some View {
    ZStack {
      Color.black.ignoresSafeArea()
      if state == .scanning || state == .rejected, PhraseScanner.isAvailable {
        PhraseScanner(onCode: onCode).ignoresSafeArea()
      }
      switch state {
      case .scanning, .rejected:
        VStack(spacing: Spacing.page) {
          VStack(spacing: Spacing.tight) {
            Text("Scan the Code on Your Computer").textRole(.title).foregroundStyle(.white)
            Text(SettingsCopy.macHint).textRole(.tiny).foregroundStyle(.white.opacity(0.75)).multilineTextAlignment(.center)
          }
          .padding(.horizontal, Spacing.large)
          Spacer()
          FinderCorners().frame(width: 250, height: 250)
          if state == .rejected {
            Text("Not a Gaz sync code.")
              .textRole(.supporting)
              .fontWeight(.medium)
              .foregroundStyle(SemanticPalette.onAccent.style)
              .padding(.horizontal, Spacing.page)
              .padding(.vertical, Spacing.tight)
              .background(SemanticColor.destructive.color, in: .capsule)
          }
          Spacer()
          VStack(spacing: Spacing.small) {
            Button(SettingsCopy.enterRecoveryPhrase, action: enterPhrase)
              .buttonStyle(.glass)
              .controlSize(.large)
            Button(String(localized: "Cancel")) { dismiss() }
              .foregroundStyle(.white)
              .frame(minHeight: HitTarget.minimum)
          }
        }
        .padding(.vertical, Spacing.large)
      case .denied:
        message(String(localized: "Allow Camera Access"), detail: String(localized: "Gaz needs the camera to scan the code on your computer."), systemImage: "gearshape", action: String(localized: "Open Settings")) {
          if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
        }
      case .unavailable:
        message(String(localized: "Can’t Scan on This iPhone"), detail: String(localized: "Enter the recovery phrase from your computer instead."), systemImage: "camera", action: SettingsCopy.enterRecoveryPhrase, run: enterPhrase)
      }
    }
    .overlay(alignment: .topLeading) {
      if state == .denied || state == .unavailable {
        Button(String(localized: "Cancel")) { dismiss() }
          .buttonStyle(.glass)
          .padding(Spacing.page)
      }
    }
    .preferredColorScheme(.dark)
  }

  private func message(_ title: String, detail: String, systemImage: String, action: String, run: @escaping () -> Void) -> some View {
    VStack(spacing: Spacing.page) {
      Image(systemName: systemImage)
        .resizable()
        .scaledToFit()
        .frame(width: 48, height: 48)
        .foregroundStyle(.white.opacity(0.8))
        .accessibilityHidden(true)
      Text(title).textRole(.title).foregroundStyle(.white)
      Text(detail).textRole(.tiny).foregroundStyle(.white.opacity(0.75)).multilineTextAlignment(.center)
      Button(action, action: run).buttonStyle(.glass).controlSize(.large)
    }
    .padding(Spacing.large)
  }
}

nonisolated struct FinderCorners: Shape {
  func path(in rect: CGRect) -> Path {
    let arm = rect.width * 0.18
    var path = Path()
    for (corner, dx, dy) in [(CGPoint(x: rect.minX, y: rect.minY), 1.0, 1.0), (CGPoint(x: rect.maxX, y: rect.minY), -1.0, 1.0), (CGPoint(x: rect.minX, y: rect.maxY), 1.0, -1.0), (CGPoint(x: rect.maxX, y: rect.maxY), -1.0, -1.0)] {
      path.move(to: CGPoint(x: corner.x, y: corner.y + dy * arm))
      path.addLine(to: corner)
      path.addLine(to: CGPoint(x: corner.x + dx * arm, y: corner.y))
    }
    return path.strokedPath(StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
  }
}
#endif
