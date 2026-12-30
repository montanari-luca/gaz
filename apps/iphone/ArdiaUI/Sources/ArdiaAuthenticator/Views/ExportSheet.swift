#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UniformTypeIdentifiers

struct ExportSheet: View {
  enum Step: Hashable {
    case kinds
    case file(AuthenticatorExport)
    case google
    case anotherApp
    case sent
    case codes(AuthenticatorLinks)
    case saved(AuthenticatorExport, String)
  }

  let source: any AuthenticatorSource
  let close: () -> Void
  @State private var step = Step.kinds
  @State private var document: ExportedFile?
  @State private var failed = false

  var body: some View {
    SheetPage(title: String(localized: "Export Codes")) {
      switch step {
      case .kinds: kinds
      case .file(let kind): filePage(kind)
      case .google:
        SecretForm(
          fields: [.own], action: String(localized: "Show QR Codes"),
          footer: String(localized: "In the app, choose Transfer accounts, then Import accounts, and scan each code."),
          submit: { texts async throws(AuthenticatorProblem) in step = .codes(try await source.googleLinks(password: texts[0])) }
        ) {}
      case .anotherApp:
        SecretForm(
          fields: [.own], action: String(localized: "Choose an App"),
          footer: String(localized: "iOS asks which app gets your codes and passes them on without making a file."),
          submit: { texts async throws(AuthenticatorProblem) in if try await source.sendToAnotherApp(password: texts[0]) { step = .sent } }
        ) {}
      case .sent:
        ContentUnavailableView {
          Label(String(localized: "Codes Sent"), systemImage: "checkmark.circle")
        } description: {
          Text("Finish in the other app. Your codes stay in Gaz too.")
        } actions: {
          Button(String(localized: "Done"), action: close).buttonStyle(.ardia(.primary))
        }
      case .codes(let links): GoogleCodesPage(links: links, close: close)
      case .saved(let kind, let name):
        ContentUnavailableView {
          Label(String(localized: "Saved “\(name)”"), systemImage: "checkmark.circle")
        } description: {
          Text(kind.isReadable ? String(localized: "Delete this file as soon as you’ve imported it. Anyone who opens it can make your codes.") : AuthenticatorCopy.keepBackupPassword)
        } actions: {
          Button(String(localized: "Done"), action: close).buttonStyle(.ardia(.primary))
        }
      }
    }
  }

  private var kinds: some View {
    Form {
      Section {
        Button { step = .anotherApp } label: {
          AuthenticatorRow(
            title: String(localized: "Another App on This iPhone"), detail: String(localized: "Straight to Passwords or another app that takes codes"),
            systemImage: "arrow.right.arrow.left")
        }
        ForEach(AuthenticatorExport.allCases) { kind in
          Button { step = .file(kind) } label: { AuthenticatorRow(title: kind.title, detail: kind.detail, systemImage: kind.systemImage) }
        }
        Button { step = .google } label: {
          AuthenticatorRow(title: String(localized: "Google Authenticator"), detail: String(localized: "QR codes to scan with your other phone"), systemImage: "qrcode")
        }
      }
      .buttonStyle(.ardiaRow)
    }
  }

  private func filePage(_ kind: AuthenticatorExport) -> some View {
    SecretForm(
      fields: kind == .backup ? [.own, .backup, .backupAgain] : [.own], action: String(localized: "Choose Where to Save"),
      footer: failed ? AuthenticatorCopy.text(.couldNotSave) : kind.isReadable ? AuthenticatorCopy.readableExport : AuthenticatorCopy.keepBackupPassword,
      submit: { texts async throws(AuthenticatorProblem) in
        failed = false
        document = ExportedFile(file: try await source.export(kind, password: texts[0], backupPassword: texts.count > 1 ? texts[1] : ""))
      }
    ) {}
    .fileExporter(
      isPresented: Binding(get: { document != nil }, set: { if !$0 { document = nil } }), document: document, contentType: document?.type ?? .data,
      defaultFilename: document?.file.name
    ) { result in
      document = nil
      switch result {
      case .success(let url): step = .saved(kind, url.lastPathComponent)
      case .failure: failed = true
      }
    }
  }
}

private struct ExportedFile: FileDocument {
  nonisolated static let readableContentTypes: [UTType] = [.data]

  let file: AuthenticatorFile

  var type: UTType { UTType(filenameExtension: (file.name as NSString).pathExtension) ?? .data }

  init(file: AuthenticatorFile) { self.file = file }

  nonisolated init(configuration: ReadConfiguration) throws { throw CocoaError(.featureUnsupported) }

  nonisolated func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: file.data) }
}

private struct GoogleCodesPage: View {
  let links: AuthenticatorLinks
  let close: () -> Void
  @State private var at = 0

  var body: some View {
    Form {
      if links.links.indices.contains(at), let image = PictureCodes.draw(links.links[at]) {
        Section {
          Image(decorative: image, scale: 1)
            .interpolation(.none)
            .resizable()
            .scaledToFit()
            .padding(Spacing.page)
            .background(.white, in: .rect(cornerRadius: Radius.card, style: .continuous))
            .frame(maxWidth: 320)
            .frame(maxWidth: .infinity)
            .privacySensitive()
            .accessibilityLabel(Text("QR code \(at + 1) of \(links.links.count)"))
            .listRowBackground(Color.clear)
        } footer: {
          Text(links.links.count > 1 ? String(localized: "QR code \(at + 1) of \(links.links.count)") : String(localized: "Scan it with Google Authenticator."))
            .textRole(.supporting)
            .frame(maxWidth: .infinity)
        }
      }
      if !links.skipped.isEmpty {
        Section(String(localized: "Google Authenticator can’t hold these")) {
          ForEach(Array(links.skipped.enumerated()), id: \.offset) { _, skip in
            VStack(alignment: .leading, spacing: Spacing.micro) {
              Text(skip.title).textRole(.body)
              Text(skip.why).textRole(.tiny).foregroundStyle(SemanticColor.supporting.scheme.style)
            }
          }
        }
      }
      Section {
        Button(at + 1 < links.links.count ? String(localized: "Next QR Code") : String(localized: "Done")) {
          if at + 1 < links.links.count { at += 1 } else { close() }
        }
        .buttonStyle(.ardia(.primary, fullWidth: true))
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
      }
    }
  }
}
#endif
