#if os(iOS)
import ArdiaDesign
import SwiftUI

public struct DeviceTabsSheet: View {
  private let desk: any DeviceTabsDesk
  @State private var noticeBefore: TabNotice?
  @Environment(AppModel.self) private var app: AppModel?
  @Environment(\.dismiss) private var dismiss

  public init(desk: any DeviceTabsDesk) {
    self.desk = desk
    _noticeBefore = State(initialValue: desk.tabNotice)
  }

  public var body: some View {
    NavigationStack {
      List {
        ForEach(desk.deviceTabs) { device in
          Section {
            ForEach(Array(device.pages.enumerated()), id: \.offset) { _, page in row(page, on: device) }
            Button(DeviceTabs.bring, systemImage: "arrow.down.to.line") { bring(from: device) }
          } header: {
            Label(device.name, systemImage: device.isPhone ? "iphone" : "laptopcomputer")
          } footer: {
            if let note = device.note {
              Text(note)
                .textRole(.tiny)
            }
          }
        }
      }
      .overlay {
        if desk.deviceTabs.isEmpty {
          ContentUnavailableView(
            String(localized: "No Tabs on Your Devices"), systemImage: "macbook.and.iphone",
            description: Text("Tabs open on your other devices are listed here."))
        }
      }
      .safeAreaInset(edge: .bottom) { notice }
      .navigationTitle(DeviceTabs.title)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(String(localized: "Close"), role: .cancel) { dismiss() }
        }
      }
    }
  }

  @ViewBuilder
  private var notice: some View {
    if let notice = desk.tabNotice, notice != noticeBefore {
      VStack(spacing: Spacing.hairline) {
        Text(notice.title)
          .textRole(.body)
        Text(notice.detail)
          .textRole(.caption)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
      }
      .multilineTextAlignment(.center)
      .padding(Spacing.medium)
      .frame(maxWidth: .infinity)
      .background(.bar)
      .accessibilityElement(children: .combine)
    }
  }

  private func row(_ page: DeviceTabs.Page, on device: DeviceTabs) -> some View {
    Button { open(page) } label: {
      HStack(spacing: Spacing.medium) {
        Favicon(image: nil, pageURL: page.url, isPrivate: false, size: FaviconSize.row)
        VStack(alignment: .leading, spacing: Spacing.hairline) {
          Text(page.title.isEmpty ? page.url : page.title)
            .textRole(.body)
            .foregroundStyle(SemanticColor.text.scheme.style)
          Text(page.isClosing ? DeviceTabs.closing : ReadableHost.of(page.url) ?? page.url)
            .textRole(.caption)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
        }
        .lineLimit(1)
      }
    }
    .swipeActions {
      if device.canClose(page) {
        Button(DeviceTabs.closeThere, role: .destructive) { close(page, on: device) }
      }
    }
    .contextMenu {
      if device.canClose(page) {
        Button(DeviceTabs.closeThere, systemImage: "xmark", role: .destructive) { close(page, on: device) }
      }
    }
  }

  private func open(_ page: DeviceTabs.Page) {
    guard let app, let validated = try? app.core.validateExternalUrl(page.url, source: .sync), validated.kind == .web else { return }
    app.isIncognito = false
    app.send(.dismissAll)
    app.openPage(validated)
  }

  private func close(_ page: DeviceTabs.Page, on device: DeviceTabs) {
    Task { await desk.close(page, on: device) }
  }

  private func bring(from device: DeviceTabs) {
    app?.send(.dismissAll)
    dismiss()
    Task { await desk.bringTabs(from: device) }
  }
}
#endif
