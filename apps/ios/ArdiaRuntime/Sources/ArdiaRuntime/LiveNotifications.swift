import ArdiaDesign
import ArdiaLibrary
import ArdiaSettings
import ArdiaShell
import ArdiaSystem
import ArdiaWeb
import Foundation
import QuickLook
import UIKit
import UserNotifications

public final class LiveNotifications: NSObject {
  public private(set) var state = NotificationsState()
  public var stateChanged: ((NotificationsState) -> Void)?

  private let center: UNUserNotificationCenter
  private let preferences: NotificationPreferences
  private let downloads: DownloadCenter
  private weak var model: AppModel?
  weak var library: LiveLibrarySource?
  private var forward: (any DownloadObserving)?
  private var askedThisLaunch = false
  private var wanted: ScheduledNotices?
  private var planning: Task<Void, Never>?
  public var openScheduled: ((ScheduledTap) async -> String?)?
  public var receivedText: ((String) async -> (from: String?, text: String)?)?
  public var opensByItself: ((String) async -> Bool)?
  private var preview: FilePreview?
  private weak var privatePreviewController: UIViewController?

  public init(model: AppModel, downloads: DownloadCenter, center: UNUserNotificationCenter = .current(), preferences: NotificationPreferences = NotificationPreferences()) {
    self.model = model
    self.downloads = downloads
    self.center = center
    self.preferences = preferences
    super.init()
    center.delegate = self
    center.setNotificationCategories(SystemNotices.categories())
    state = NotificationsState(access: .notAsked, downloads: preferences.isOn(.downloads), macTabs: preferences.isOn(.macTabs), scheduled: preferences.isOn(.scheduled), received: preferences.isOn(.received))
    NotificationCenter.default.addObserver(self, selector: #selector(appWillResignActive), name: UIApplication.willResignActiveNotification, object: nil)
  }

  @objc private func appWillResignActive() {
    dismissPrivatePreview()
  }

  public func dismissPrivatePreview() {
    guard let controller = privatePreviewController else { return }
    privatePreviewController = nil
    preview = nil
    controller.dismiss(animated: false)
  }

  public func watch(_ downloads: DownloadCenter) {
    forward = downloads.observer
    downloads.observer = self
    downloads.onPublicPassFinished = { [weak self] in self?.askIfUseful(.downloads) }
  }

  public func refresh() async {
    let status = await center.notificationSettings().authorizationStatus
    let access: NotificationAccess =
      switch status {
      case .notDetermined: .notAsked
      case .denied: .denied
      default: .allowed
      }
    update { $0.access = access }
  }

  public func set(_ kind: NotificationKind, on: Bool) {
    preferences.set(Self.topic(kind), on)
    update {
      switch kind {
      case .downloads: $0.downloads = on
      case .macTabs: $0.macTabs = on
      case .scheduled: $0.scheduled = on
      case .received: $0.received = on
      }
    }
    if kind == .scheduled { Task { await plan() } }
  }

  public func receivedTabs(_ notices: [ReceivedTabNotice]) {
    guard !notices.isEmpty else { return }
    if isActive {
      askIfUseful(.macTabs)
    } else {
      post(SystemNotices.macTabs(notices), topic: .macTabs)
    }
  }

  public func received(_ notices: [ParcelNotice]) {
    let isActive = isActive
    let canPost = state.access == .allowed && preferences.isOn(.received)
    let split = Self.split(notices, isActive: isActive, isCovered: isActive && isCovered, canPost: canPost)
    post(split.posted, topic: .received)
    for notice in split.shown { show(notice) }
    if isActive, notices.contains(where: \.isReceived) { askIfUseful(.received) }
  }

  nonisolated static func split(_ notices: [ParcelNotice], isActive: Bool, isCovered: Bool, canPost: Bool) -> (posted: [NotificationDraft], shown: [ParcelNotice]) {
    guard isActive else { return (notices.compactMap(\.draft), []) }
    guard isCovered, canPost else { return ([], notices) }
    return (notices.compactMap(\.draft), notices.filter { $0.draft == nil })
  }

  private func isShown(category: String, info: [String: String]) async -> Bool {
    await Self.isShown(category: category, info: info) { await opensByItself?($0) == true }
  }

  static func isShown(category: String, info: [String: String], opensByItself: (String) async -> Bool) async -> Bool {
    guard category == NotificationDraft.Category.scheduled.rawValue, let opening = info[SystemNotices.scheduledKey] else { return true }
    return await !opensByItself(opening)
  }

  private func show(_ notice: ParcelNotice) {
    guard let model else { return }
    var toast = Toast(
      key: "parcel-" + UUID().uuidString, title: notice.title, detail: notice.detail, systemImage: "paperplane",
      tone: notice.isProblem ? .warning : .neutral, outcome: notice.isProblem ? .error : .success)
    switch notice {
    case .text(_, _, let text):
      toast.action = Toast.Action(title: String(localized: "Copy")) { [weak model] in ReceivedText.copy(text, core: model?.core) }
    case .file:
      toast.action = Toast.Action(title: String(localized: "Show")) { [weak self, weak model] in
        if let model { self?.showDownloads(model) }
      }
    case .notReceived, .sent, .notSent: break
    }
    model.toasts.show(toast)
  }

  public func showFinishedDownload(id: UUID, name: String, isPrivate: Bool) {
    if isActive {
      if !isPrivate { askIfUseful(.downloads) }
    } else {
      post([SystemNotices.download(id: id, name: name, isPrivate: isPrivate)], topic: .downloads)
    }
  }

  public func keep(_ scheduled: ScheduledNotices) async {
    wanted = scheduled
    if !scheduled.waiting.isEmpty { askIfUseful(.scheduled) }
    await plan()
    wanted?.late = []
  }

  private func plan() async {
    let task = Task { [previous = planning] in
      await previous?.value
      await self.performPlan()
    }
    planning = task
    await task.value
  }

  private func performPlan() async {
    guard let wanted else { return }
    let isAllowed = switch await center.notificationSettings().authorizationStatus {
    case .authorized, .provisional, .ephemeral: true
    default: false
    }
    let category = NotificationDraft.Category.scheduled.rawValue
    let pending = await center.pendingNotificationRequests().filter { $0.content.categoryIdentifier == category }.map {
      ScheduledNotices.Pending(id: $0.identifier, body: $0.content.body, url: $0.content.userInfo[SystemNotices.urlKey] as? String)
    }
    let delivered = await center.deliveredNotifications().filter { $0.request.content.categoryIdentifier == category }.map(\.request.identifier)
    let changes = wanted.changes(pending: pending, delivered: delivered, isOn: isAllowed && preferences.isOn(.scheduled))
    if !changes.removePending.isEmpty { center.removePendingNotificationRequests(withIdentifiers: changes.removePending) }
    if !changes.removeDelivered.isEmpty { center.removeDeliveredNotifications(withIdentifiers: changes.removeDelivered) }
    for draft in changes.add { try? await center.add(draft.request()) }
  }

  private var isActive: Bool { UIApplication.shared.applicationState == .active }
  private var isCovered: Bool { model?.shell.isPresenting == true || FolderPicker.topController()?.presentingViewController != nil }

  private func update(_ change: (inout NotificationsState) -> Void) {
    var next = state
    change(&next)
    guard next != state else { return }
    state = next
    stateChanged?(next)
  }

  private func askIfUseful(_ topic: NotificationTopic) {
    guard preferences.isOn(topic), isActive, !askedThisLaunch else { return }
    askedThisLaunch = true
    let center = center
    Task {
      guard await center.notificationSettings().authorizationStatus == .notDetermined else { return }
      _ = try? await center.requestAuthorization(options: [.alert, .sound, .providesAppNotificationSettings])
      await refresh()
      await plan()
    }
  }

  private func post(_ drafts: [NotificationDraft], topic: NotificationTopic) {
    guard preferences.isOn(topic), !drafts.isEmpty else { return }
    let center = center
    let requests = drafts.map { $0.request() }
    Task {
      switch await center.notificationSettings().authorizationStatus {
      case .authorized, .provisional, .ephemeral:
        for request in requests { try? await center.add(request) }
      default:
        break
      }
    }
  }

  static func topic(_ kind: NotificationKind) -> NotificationTopic {
    switch kind {
    case .downloads: .downloads
    case .macTabs: .macTabs
    case .scheduled: .scheduled
    case .received: .received
    }
  }

  func handle(_ response: NotificationResponse) async {
    guard let model else { return }
    switch response {
    case .openDownload(let id):
      let item = downloads.items.first { $0.id == id }
      if item == nil, let library, await Self.openSavedPass(id, library: library, downloads: downloads) { return }
      let isPrivate = item?.isPrivate == true
      if isPrivate {
        guard Self.enterPrivateContext(model) else { return }
      }
      guard let file = finishedFile(id) else { return showDownloads(model) }
      if let kind = item?.walletPass, downloads.openWalletPass(file, kind: kind, isPrivate: isPrivate) { return }
      guard await present(file, isPrivate: isPrivate) else {
        showDownloads(model)
        return
      }
    case .showDownloadInFiles(let id):
      if downloads.items.contains(where: { $0.id == id && $0.isPrivate }) {
        guard Self.enterPrivateContext(model) else { return }
        guard let file = finishedFile(id), await present(file, isPrivate: true) else {
          showDownloads(model)
          return
        }
        return
      }
      guard let folder = finishedFile(id, allowPrivate: false) ?? DownloadCenter.standardDirectory(),
        let url = URL(string: "shareddocuments://" + folder.path(percentEncoded: true))
      else { return }
      let opened = await UIApplication.shared.open(url)
      if !opened { showDownloads(model) }
    case .showDownloads:
      showDownloads(model)
    case .openTab(let url):
      guard let page = try? model.core.validateExternalUrl(url, source: .sync), page.kind == .web else { return }
      model.send(.dismissForNavigation)
      if let open = model.tabs.tabs.first(where: { !$0.isPrivate && $0.url == page.url }) {
        model.selectTab(id: open.id)
      } else {
        model.openPage(page)
      }
    case .openScheduled(let tap):
      guard let tab = await openScheduled?(tap) else { return }
      model.isIncognito = false
      model.send(.dismissAll)
      model.refreshTabs()
      model.selectTab(id: tab)
    case .showText(let key):
      guard let notice = await Self.open(text: key, in: model, read: { await self.receivedText?(key) }) else { return }
      show(notice)
    case .copyText(let key):
      guard let received = await receivedText?(key) else { return }
      ReceivedText.copy(received.text, core: model.core)
      model.toasts.show(Toast(key: "parcel-copied", title: String(localized: "Copied"), systemImage: "doc.on.doc", outcome: .success))
    case .showTabs:
      model.send(.dismissAll)
      model.isIncognito = false
      model.send(.openDeck)
    }
  }

  static func open(text key: String, in model: AppModel, read: () async -> (from: String?, text: String)?) async -> ParcelNotice? {
    model.send(.dismissAll)
    guard let received = await read() else {
      model.toasts.show(
        Toast(key: "parcel-missing", title: String(localized: "Couldn’t Show This Text"), systemImage: "paperplane", tone: .warning, outcome: .error))
      return nil
    }
    return .text(key: key, from: received.from, text: received.text)
  static func openSavedPass(_ id: UUID, library: LiveLibrarySource, downloads: DownloadCenter) async -> Bool {
    guard let saved = try? await library.savedDownload(id: id.uuidString.lowercased()),
      let file = saved.fileURL, let kind = saved.walletPass
    else { return false }
    return downloads.openWalletPass(file, kind: kind, isPrivate: false)
  }

  public static func openPass(_ file: URL, kind: WalletPassKind, isPrivate: Bool, model: AppModel, downloads: DownloadCenter) -> Bool {
    guard kind.isSupported, !isPrivate || enterPrivateContext(model) else { return false }
    return downloads.openWalletPass(file, kind: kind, isPrivate: isPrivate)
  }

  private func showDownloads(_ model: AppModel) {
    model.send(.closeSearch)
    model.send(.present(.library(.downloads)))
  }

  static func enterPrivateContext(_ model: AppModel) -> Bool {
    if model.isShowingPrivate, model.showsPrivatePage { return true }
    let selected = model.selectedTab
    guard let tab = selected?.isPrivate == true ? selected : model.tabs.tabs.first(where: \.isPrivate) else { return false }
    let previous = model.isIncognito
    model.isIncognito = true
    guard model.selectTab(id: tab.id) else {
      model.isIncognito = previous
      return false
    }
    return model.isShowingPrivate && model.showsPrivatePage
  }

  static func finishedFile(for id: UUID, in downloads: DownloadCenter, allowPrivate: Bool = true) -> URL? {
    downloads.finishedFile(for: id, allowPrivate: allowPrivate)
  }

  private func finishedFile(_ id: UUID, allowPrivate: Bool = true) -> URL? {
    Self.finishedFile(for: id, in: downloads, allowPrivate: allowPrivate)
  }

  private func present(_ file: URL, isPrivate: Bool) async -> Bool {
    for _ in 0..<20 {
      if isActive, !isPrivate || model?.isShowingPrivate == true, let presenter = FolderPicker.topController() {
        let preview = FilePreview(file: file)
        self.preview = preview
        let controller = QLPreviewController()
        controller.dataSource = preview
        if isPrivate { privatePreviewController = controller }
        presenter.present(controller, animated: true)
        return true
      }
      try? await Task.sleep(for: .milliseconds(100))
    }
    return false
  }

  private func openSettings() {
    guard let model else { return }
    model.send(.closeSearch)
    model.send(.present(.settings(page: "notifications")))
  }
}

extension LiveNotifications: DownloadObserving {
  public func downloadChanged(_ item: DownloadCenter.Item) {
    forward?.downloadChanged(item)
    switch item.phase {
    case .running:
      if !item.isPrivate, item.walletPass?.isSupported != true { askIfUseful(.downloads) }
    case .finished:
      guard !isActive else { return }
      showFinishedDownload(id: item.id, name: item.name, isPrivate: item.isPrivate)
    case .failed:
      break
    }
  }
}

extension LiveNotifications: UNUserNotificationCenterDelegate {
  nonisolated public func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
    let content = response.notification.request.content
    guard
      let parsed = NotificationResponse.parse(
        action: response.actionIdentifier, category: content.categoryIdentifier, info: NotificationResponse.strings(content.userInfo))
    else { return }
    await handle(parsed)
  }

  nonisolated public func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
    let content = notification.request.content
    let info = NotificationResponse.strings(content.userInfo)
    return await isShown(category: content.categoryIdentifier, info: info) ? [.banner, .list, .sound] : []
  }

  nonisolated public func userNotificationCenter(_ center: UNUserNotificationCenter, openSettingsFor notification: UNNotification?) {
    Task { @MainActor in self.openSettings() }
  }
}

final class FilePreview: NSObject, QLPreviewControllerDataSource {
  let file: URL

  init(file: URL) {
    self.file = file
  }

  func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }

  func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> any QLPreviewItem {
    file as NSURL
  }
}
