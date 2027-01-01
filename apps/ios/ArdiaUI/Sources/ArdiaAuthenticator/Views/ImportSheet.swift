#if os(iOS)
import ArdiaDesign
import ArdiaShell
import AVFoundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct ImportSheet: View {
  nonisolated static let largestFile = 32 * 1024 * 1024

  enum Step: Hashable {
    case reading
    case sources
    case backupPassword
    case preview(AuthenticatorPreview)
    case done(AuthenticatorAdded, fileLeft: Bool)
  }

  let source: any AuthenticatorSource
  let startsScanning: Bool
  let arrival: AuthenticatorArrival?
  let close: () -> Void

  @State private var step: Step
  @State private var scans: Bool
  @State private var picksFile = false
  @State private var picksPhotos = false
  @State private var photos: [PhotosPickerItem] = []
  @State private var file: URL?
  @State private var work = AuthenticatorWork()

  init(source: any AuthenticatorSource, startsScanning: Bool, arrival: AuthenticatorArrival? = nil, close: @escaping () -> Void) {
    self.source = source
    self.startsScanning = startsScanning
    self.arrival = arrival
    self.close = close
    _step = State(initialValue: arrival == nil ? .sources : .reading)
    _scans = State(initialValue: startsScanning)
  }

  var body: some View {
    SheetPage(title: String(localized: "Import Codes")) {
      switch step {
      case .reading: LoadingIndicator(.spinner, tint: SemanticColor.supporting.color).frame(maxWidth: .infinity, maxHeight: .infinity)
      case .sources: sources
      case .backupPassword:
        SecretForm(
          fields: [.backup], action: String(localized: "Open Backup"), footer: String(localized: "Type the password you chose when you made this backup."),
          submit: { texts async throws(AuthenticatorProblem) in step = .preview(try await source.openBackup(password: texts[0])) }
        ) {}
      case .preview(let preview):
        ImportPreviewPage(
          source: source, preview: preview, note: isTransfer ? AuthenticatorCopy.onlyCodes : nil, scanNext: { scans = true }, choosePhotos: { picksPhotos = true }, problem: work.problem
        ) { added, deletesFile in
          step = .done(added, fileLeft: deletesFile && !trashFile())
        }
        .id(preview)
      case .done(let added, let fileLeft):
        ContentUnavailableView {
          Label(AuthenticatorCopy.added(added), systemImage: "checkmark.circle")
        } description: {
          Text(fileLeft ? AuthenticatorCopy.trashFailed : String(localized: "Try signing in with a code from Gaz before you delete the old app."))
        } actions: {
          Button(String(localized: "Done"), action: close).buttonStyle(.ardia(.primary))
        }
      }
    }
    .task {
      guard step == .reading, let arrival else { return }
      let read = await work.run { () async throws(AuthenticatorProblem) in show(try await read(arrival)) }
      if !read { step = .sources }
    }
    .fileImporter(isPresented: $picksFile, allowedContentTypes: [.item]) { picked in
      guard case .success(let url) = picked else { return }
      read(file: url)
    }
    .photosPicker(isPresented: $picksPhotos, selection: $photos, matching: .images)
    .onChange(of: photos) { _, chosen in
      guard !chosen.isEmpty else { return }
      photos = []
      read(photos: chosen)
    }
    .fullScreenCover(isPresented: $scans, onDismiss: { if startsScanning, step == .sources, !work.isBusy, work.problem == nil { close() } }) {
      SetupCodeScannerCover { code in
        scans = false
        read { () async throws(AuthenticatorProblem) in try await source.read(text: code) }
      }
    }
  }

  private var sources: some View {
    Form {
      Section {
        ForEach(ImportSource.allCases) { row in
          if row == .google {
            Menu {
              Button(String(localized: "Scan QR Codes"), systemImage: "qrcode.viewfinder") { scans = true }
              Button(String(localized: "Choose Screenshots"), systemImage: "photo") { picksPhotos = true }
            } label: {
              label(row)
            }
          } else {
            Button { picksFile = true } label: { label(row) }
          }
        }
        .buttonStyle(.ardiaRow)
        .disabled(work.isBusy)
      } footer: {
        VStack(alignment: .leading, spacing: Spacing.tight) {
          ProblemText(problem: work.problem)
          Text(AuthenticatorCopy.withoutExports).textRole(.tiny)
        }
      }
      Section {
        PasteButton(payloadType: String.self) { strings in
          let text = strings.joined(separator: "\n")
          Task { @MainActor in read { () async throws(AuthenticatorProblem) in try await source.read(text: text) } }
        }
      } header: {
        Text("Setup Links")
      } footer: {
        Text("Paste links that start with otpauth, one on each line.").textRole(.tiny)
      }
    }
  }

  private func label(_ row: ImportSource) -> some View {
    AuthenticatorRow(title: row.title, detail: row.detail, systemImage: row.systemImage)
  }

  private func read(_ read: @escaping () async throws(AuthenticatorProblem) -> AuthenticatorRead) {
    Task {
      await work.run { () async throws(AuthenticatorProblem) in show(try await read()) }
    }
  }

  private func read(_ arrival: AuthenticatorArrival) async throws(AuthenticatorProblem) -> AuthenticatorRead {
    switch arrival {
    case .links(let text): try await source.read(text: text)
    case .transfer(let token): try await source.read(transfer: token)
    }
  }

  private var isTransfer: Bool { if case .transfer = arrival { true } else { false } }

  private func show(_ read: AuthenticatorRead) {
    switch read {
    case .preview(let preview): step = .preview(preview)
    case .backupLocked: step = .backupPassword
    }
  }

  private func read(file url: URL) {
    file = url
    read { () async throws(AuthenticatorProblem) in
      guard let data = await Self.contents(of: url) else { throw .couldNotRead }
      if let type = UTType(filenameExtension: url.pathExtension), type.conforms(to: .image) {
        guard let links = await PictureCodes.read(data) else { throw .couldNotRead }
        return try await source.read(pictureLinks: links, name: url.lastPathComponent)
      }
      return try await source.read(file: AuthenticatorFile(name: url.lastPathComponent, data: data))
    }
  }

  private func read(photos: [PhotosPickerItem]) {
    file = nil
    read { () async throws(AuthenticatorProblem) in
      var links: [String] = []
      for photo in photos {
        guard let data = try? await photo.loadTransferable(type: Data.self), let found = await PictureCodes.read(data) else { throw .couldNotRead }
        links += found
      }
      return try await source.read(pictureLinks: links, name: nil)
    }
  }

  @concurrent private static func contents(of url: URL) async -> Data? {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= largestFile else { return nil }
    return try? Data(contentsOf: url)
  }

  private func trashFile() -> Bool {
    guard let file else { return true }
    let scoped = file.startAccessingSecurityScopedResource()
    defer { if scoped { file.stopAccessingSecurityScopedResource() } }
    self.file = nil
    return (try? FileManager.default.trashItem(at: file, resultingItemURL: nil)) != nil
  }
}

private struct ImportPreviewPage: View {
  let source: any AuthenticatorSource
  let preview: AuthenticatorPreview
  let note: String?
  let scanNext: () -> Void
  let choosePhotos: () -> Void
  let problem: AuthenticatorProblem?
  let imported: (AuthenticatorAdded, Bool) -> Void
  @State private var chosen: Set<Int>
  @State private var deletesFile = true
  @State private var work = AuthenticatorWork()

  init(
    source: any AuthenticatorSource, preview: AuthenticatorPreview, note: String?, scanNext: @escaping () -> Void, choosePhotos: @escaping () -> Void,
    problem: AuthenticatorProblem?, imported: @escaping (AuthenticatorAdded, Bool) -> Void
  ) {
    self.source = source
    self.preview = preview
    self.note = note
    self.scanNext = scanNext
    self.choosePhotos = choosePhotos
    self.problem = problem
    self.imported = imported
    _chosen = State(initialValue: preview.fresh)
  }

  var body: some View {
    Form {
      if preview.partsMissing > 0 {
        Section {
          Button(String(localized: "Scan Next QR Code"), systemImage: "qrcode.viewfinder", action: scanNext)
          Button(String(localized: "Choose Next Screenshot"), systemImage: "photo", action: choosePhotos)
        } header: {
          Text(AuthenticatorCopy.partsMissing(preview.partsMissing))
        }
        .buttonStyle(.ardiaRow)
        .foregroundStyle(SemanticColor.accent.scheme.style)
      }
      Section {
        ForEach(Array(preview.found.enumerated()), id: \.offset) { at, found in row(found, at: at) }
      } header: {
        Text("From \(preview.source)")
      } footer: {
        if let note { Text(note).textRole(.tiny) }
      }
      if !preview.skipped.isEmpty {
        Section(AuthenticatorCopy.skippedTitle(preview.skipped.count)) {
          ForEach(Array(preview.skipped.enumerated()), id: \.offset) { _, skip in
            VStack(alignment: .leading, spacing: Spacing.micro) {
              Text(skip.title).textRole(.body)
              Text(skip.why).textRole(.tiny).foregroundStyle(SemanticColor.supporting.scheme.style)
            }
          }
        }
      }
      if let file = preview.readableFile {
        Section {
          Toggle(String(localized: "Delete “\(file)” afterward"), isOn: $deletesFile).tint(ColorRoles.settingsSwitchTint)
        } footer: {
          Text("This file isn’t encrypted. Anyone who opens it can make your codes, so delete it as soon as you’ve imported it.").textRole(.tiny)
        }
      }
      Section {
        Button(AuthenticatorCopy.importTitle(chosen.count), action: bring)
          .buttonStyle(.ardia(.primary, fullWidth: true))
          .loading(work.isBusy)
          .disabled(chosen.isEmpty)
          .listRowInsets(EdgeInsets())
          .listRowBackground(Color.clear)
      } footer: {
        ProblemText(problem: work.problem ?? problem)
      }
    }
  }

  private func row(_ found: AuthenticatorFind, at: Int) -> some View {
    Toggle(isOn: Binding(get: { chosen.contains(at) }, set: { on in if on { chosen.insert(at) } else { chosen.remove(at) } })) {
      VStack(alignment: .leading, spacing: Spacing.micro) {
        Text(found.title).textRole(.body)
        Text(found.already ? String(localized: "Already in Gaz") : found.name)
          .textRole(.tiny)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
      }
      .lineLimit(1)
    }
    .tint(ColorRoles.settingsSwitchTint)
    .disabled(found.already)
  }

  private func bring() {
    Task {
      await work.run { () async throws(AuthenticatorProblem) in
        let added = try await source.importAccounts(chosen)
        imported(added, preview.readableFile != nil && deletesFile)
      }
    }
  }
}

private struct SetupCodeScannerCover: View {
  let onCode: (String) -> Void
  @Environment(\.dismiss) private var dismiss

  private var isDenied: Bool { [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .video)) }

  var body: some View {
    ZStack {
      Color.black.ignoresSafeArea()
      if isDenied {
        ContentUnavailableView {
          Label(String(localized: "Allow Camera Access"), systemImage: "camera")
        } description: {
          Text("Gaz needs the camera to scan setup codes.")
        } actions: {
          Button(String(localized: "Open Settings")) {
            if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
          }
          .buttonStyle(.glass)
        }
      } else if CodeScanner.isAvailable {
        CodeScanner(longest: PictureCodes.longestLink, onCode: onCode).ignoresSafeArea()
        FinderCorners().frame(width: 250, height: 250).foregroundStyle(.white).accessibilityHidden(true)
      } else {
        ContentUnavailableView(
          String(localized: "Can’t Scan on This iPhone"), systemImage: "camera", description: Text("Type the setup key or choose a screenshot instead."))
      }
      VStack {
        Text("Scan the QR Code from the Site or App")
          .textRole(.title)
          .foregroundStyle(.white)
          .multilineTextAlignment(.center)
          .opacity(isDenied || !CodeScanner.isAvailable ? 0 : 1)
        Spacer()
        Button(String(localized: "Cancel")) { dismiss() }
          .buttonStyle(.glass)
          .controlSize(.large)
      }
      .padding(Spacing.large)
    }
    .preferredColorScheme(.dark)
  }
}
#endif
