#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

struct PageMenuSheet: View {
  let source: any PageMenuSource
  let openSite: (PageMenuSite) -> Void
  @Environment(AppModel.self) private var model
  @State private var height: CGFloat?
  @State private var pending: PageMenuAction?
  @State private var feedback: String?
  @State private var feedbackTask: Task<Void, Never>?
  @State private var later: PageToOpenLater?
  @State private var isSending = false
  @State private var isListingDevices = false
  @Environment(\.parcelDesk) private var parcelDesk
  @Environment(\.deviceTabsDesk) private var deviceTabsDesk

  var body: some View {
    content
      .background { Color(.systemGroupedBackground).ignoresSafeArea() }
      .presentationDetents([height.map(PresentationDetent.height) ?? .medium])
      .presentationDragIndicator(.hidden)
      .task { await source.refresh() }
      .sheet(item: $later) { page in
        OpenLaterSheet(page: page, offer: source.facts?.openLater ?? OpenLaterOffer()) { run(.openLater($0)) }
      }
      .sheet(isPresented: $isSending) {
        if let parcelDesk { SendSheet(desk: parcelDesk) }
      }
      .sheet(isPresented: $isListingDevices) {
        if let deviceTabsDesk { DeviceTabsSheet(desk: deviceTabsDesk) }
      }
      .onDisappear {
        feedbackTask?.cancel()
        if let pending { source.perform(pending) }
      }
  }

  @ViewBuilder
  private var content: some View {
    if let facts = source.facts {
      ScrollView {
        menu(facts)
          .padding(PageMenuLayout.padding)
          .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { measured in
            let rounded = (measured - Self.windowBottomInset()).rounded(.up)
            guard rounded > 0 else { return }
            if height.map({ abs($0 - rounded) > 1 }) ?? true { height = rounded }
          }
      }
      .scrollBounceBehavior(.basedOnSize)
      .ignoresSafeArea(edges: .bottom)
    } else {
      ContentUnavailableView(String(localized: "No Page"), systemImage: "safari")
    }
  }

  private func menu(_ facts: PageMenuFacts) -> some View {
    let groups = PageMenuLayout.groups(for: facts)
    return VStack(spacing: PageMenuLayout.spacing) {
      NavCapsule(facts: facts, feedback: feedback, run: run)
      PageMenuTiles(isEnabled: facts.isWebPage, isPrivate: facts.isPrivate, run: tile, runAlternate: run)
      ForEach(Array(groups.enumerated()), id: \.offset) { index, rows in
        MenuGroup(
          rows: rows, isLast: index == groups.count - 1, run: run,
          openSite: { if let site = facts.currentSite { openSite(site) } },
          openLater: { later = OpenLater.draft(url: facts.url, title: facts.title) },
          sendParcel: { isSending = true },
          showDevices: { isListingDevices = true })
      }
    }
  }

  static func windowBottomInset() -> CGFloat {
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    guard let window = scene?.keyWindow else { return 0 }
    let floats = ThisDevice.isPad && window.traitCollection.horizontalSizeClass == .regular
    return floats ? 0 : window.safeAreaInsets.bottom
  }

  private func tile(_ tile: PageMenuTile) {
    switch tile {
    case .reader: run(.reader)
    case .find: run(.find)
    case .share: run(.share)
    case .copyLink: run(.copyLink)
    }
  }

  private func run(_ action: PageMenuAction) {
    if case .togglePin = action, let facts = source.facts {
      if PageMenuLayout.pinNeedsSync(facts) {
        source.perform(action)
        model.send(.dismissSheet)
        return
      }
      show(PageMenuLayout.pinFeedback(wasPinned: PageMenuLayout.isPinned(facts)))
    }
    if case .toggleReadingList = action, let facts = source.facts {
      show(PageMenuLayout.readingListFeedback(wasSaved: PageMenuLayout.isSavedForLater(facts)))
    }
    if action == .copyLink || action == .copyLinkAsMarkdown { show(PageMenuLayout.copiedFeedback) }
    guard PageMenuLayout.closesMenu(action) else {
      source.perform(action)
      return
    }
    if PageMenuLayout.runsAfterDismissal(action) {
      pending = action
    } else {
      source.perform(action)
    }
    model.send(.dismissSheet)
  }

  private func show(_ text: String) {
    feedbackTask?.cancel()
    withAnimation(Motion.fade) { feedback = text }
    feedbackTask = Task {
      try? await Task.sleep(for: PageMenuLayout.feedbackDuration)
      guard !Task.isCancelled else { return }
      withAnimation(Motion.fade) { feedback = nil }
    }
  }
}
#endif
