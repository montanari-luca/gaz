#if os(iOS)
import ArdiaDesign
import CoreTransferable
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

nonisolated struct ChosenFile: Hashable, Sendable {
  var url: URL
  var name: String
  var isCopy = false

  func discard() {
    if isCopy { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
  }
}

nonisolated struct PickedMedia: Transferable {
  let file: ChosenFile

  static var transferRepresentation: some TransferRepresentation {
    FileRepresentation(importedContentType: .item) { received in
      let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
      let copy = folder.appending(path: received.file.lastPathComponent)
      try FileManager.default.copyItem(at: received.file, to: copy)
      return PickedMedia(file: ChosenFile(url: copy, name: copy.lastPathComponent, isCopy: true))
    }
  }
}

public struct SendSheet: View {
  private let desk: any ParcelDesk
  @State private var text = ""
  @State private var file: ChosenFile?
  @State private var place: OpenPlace?
  @State private var photo: PhotosPickerItem?
  @State private var isChoosingFile = false
  @State private var isLoadingPhoto = false
  @State private var isSending = false
  @State private var problem: String?
  @State private var sent = 0
  @State private var copied: String?
  @FocusState private var isWriting: Bool
  @Environment(AppModel.self) private var app: AppModel?
  @Environment(\.dismiss) private var dismiss

  public init(desk: any ParcelDesk, file: URL? = nil) {
    self.desk = desk
    _file = State(initialValue: file.map { ChosenFile(url: $0, name: $0.lastPathComponent) })
  }

  private var offer: SendOffer { desk.sendOffer ?? SendOffer(places: [.everywhere], takesFiles: false) }
  private var chosen: OpenPlace { place.flatMap { place in offer.places.first { $0.to == place.to } } ?? offer.places[0] }

  public var body: some View {
    NavigationStack {
      Form {
        what
        destination
        recent
      }
      .navigationTitle(String(localized: "Send to Device"))
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(String(localized: "Close"), role: .cancel) { dismiss() }
        }
        ToolbarItem(placement: .confirmationAction) {
          Button(isSending ? String(localized: "Sending…") : String(localized: "Send"), action: send)
            .disabled(isSending || isLoadingPhoto || desk.sendOffer == nil)
        }
      }
      .fileImporter(isPresented: $isChoosingFile, allowedContentTypes: [.item]) { result in
        guard case .success(let url) = result else { return }
        choose(ChosenFile(url: url, name: url.lastPathComponent))
      }
      .onChange(of: photo) { _, picked in load(picked) }
      .onChange(of: text) { problem = nil }
      .sensoryFeedback(.success, trigger: sent)
      .onDisappear { file?.discard() }
    }
    .presentationDetents([.medium, .large])
  }

  private var what: some View {
    Section {
      if let file {
        HStack(spacing: Spacing.small) {
          Label(file.name, systemImage: "doc")
            .lineLimit(1)
            .truncationMode(.middle)
          Spacer(minLength: Spacing.small)
          Button(String(localized: "Remove")) { choose(nil) }
            .buttonStyle(.ardia(.borderless))
        }
      } else {
        TextField(String(localized: "Text or a link"), text: $text, axis: .vertical)
          .lineLimit(3...8)
          .focused($isWriting)
        if offer.takesFiles {
          let photoTitle = isLoadingPhoto ? String(localized: "Getting the Photo…") : String(localized: "Choose Photo…")
          PhotosPicker(selection: $photo, matching: .any(of: [.images, .videos]), preferredItemEncoding: .current) {
            Label(photoTitle, systemImage: "photo")
          }
          .disabled(isLoadingPhoto)
          Button { isChoosingFile = true } label: {
            Label(String(localized: "Choose File…"), systemImage: "folder")
          }
        }
      }
    } footer: {
      if let problem {
        Text(problem)
          .textRole(.tiny)
          .foregroundStyle(SemanticColor.destructive.scheme.style)
      }
    }
  }

  private var destination: some View {
    Section {
      Picker(String(localized: "Send to"), selection: Binding(get: { chosen }, set: { place = $0 })) {
        ForEach(offer.places) { Text($0.label).tag($0) }
      }
    } footer: {
      if let note = ParcelCopy.note(offer, place: chosen) {
        Text(note)
          .textRole(.tiny)
      }
    }
  }

  @ViewBuilder
  private var recent: some View {
    let items = desk.parcelItems
    if !items.isEmpty {
      Section {
        ForEach(items) { item in
          ParcelRow(item: item, isCopied: copied == item.id) { copy(item) }
            .swipeActions {
              Button(item.forgetLabel, role: .destructive) { desk.forget(item) }
            }
        }
      } header: {
        HStack {
          Text("Recent")
          Spacer()
          if items.contains(where: { $0.stage == .here }) {
            Button(String(localized: "Clear")) { desk.forgetReceived() }
              .textRole(.caption)
          }
        }
      }
    }
  }

  private func copy(_ item: ParcelItem) {
    guard let text = item.text else { return }
    ReceivedText.copy(text, core: app?.core)
    copied = item.id
  }

  private func choose(_ next: ChosenFile?) {
    file?.discard()
    file = next
    photo = nil
    problem = nil
    isWriting = false
  }

  private func load(_ picked: PhotosPickerItem?) {
    guard let picked else { return }
    isLoadingPhoto = true
    Task {
      let media = try? await picked.loadTransferable(type: PickedMedia.self)
      isLoadingPhoto = false
      choose(media?.file)
      if media == nil { problem = String(localized: "This photo couldn’t be read.") }
    }
  }

  private func send() {
    guard let parcel = file.map({ ParcelToShare.file($0.url, name: $0.name) }) ?? Self.written(text) else {
      problem = offer.takesFiles ? ParcelCopy.nothing : ParcelCopy.nothingWritten
      return
    }
    isSending = true
    Task {
      problem = await desk.share(parcel, to: chosen)
      isSending = false
      guard problem == nil else { return }
      sent += 1
      choose(nil)
      text = ""
    }
  }

  nonisolated static func written(_ text: String) -> ParcelToShare? {
    text.allSatisfy(\.isWhitespace) ? nil : .text(text)
  }
}

nonisolated extension ParcelItem {
  var forgetLabel: String {
    if case .moving = stage { return String(localized: "Cancel") }
    return String(localized: "Remove")
  }
}

struct ParcelRow: View {
  let item: ParcelItem
  let isCopied: Bool
  let copy: () -> Void

  var body: some View {
    HStack(spacing: Spacing.small) {
      Image(systemName: item.text == nil ? "doc" : "text.alignleft")
        .foregroundStyle(SemanticColor.icon.scheme.style)
        .accessibilityHidden(true)
      VStack(alignment: .leading, spacing: Spacing.hairline) {
        Text(item.title)
          .textRole(.body)
          .foregroundStyle(SemanticColor.text.scheme.style)
          .lineLimit(2)
        if case .moving(let progress?) = item.stage {
          ProgressView(value: progress)
            .accessibilityHidden(true)
        }
        Text(item.detail)
          .textRole(.caption)
          .foregroundStyle((item.stage == .failed ? SemanticColor.destructive : .supporting).scheme.style)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      if item.text != nil {
        Button(isCopied ? String(localized: "Copied") : String(localized: "Copy"), action: copy)
          .buttonStyle(.ardia(.borderless))
      }
    }
  }
}
#endif
