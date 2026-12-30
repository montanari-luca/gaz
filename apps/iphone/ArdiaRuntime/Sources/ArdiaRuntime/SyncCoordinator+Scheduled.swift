import ArdiaCoreKit
import ArdiaDesign
import ArdiaShell
import ArdiaSystem
import Foundation
import os

nonisolated extension LocalTime {
  init(_ date: Date, in timeZone: TimeZone = .current) {
    self.init(ms: date.unixMilliseconds, utcOffsetSeconds: Int32(clamping: timeZone.secondsFromGMT(for: date)))
  }
}

nonisolated extension ScheduledPage {
  var opening: String { key + "@" + opens }

  var notice: ScheduledNotice? {
    WallTime(opens).map {
      ScheduledNotice(opening: opening, url: url, title: title, opens: $0, spaceID: profileSyncId.isEmpty ? nil : profileSyncId)
    }
  }
}

nonisolated extension InboxLedger {
  static func notice(_ opening: String) -> String { "notice:" + opening }
}

extension SyncCoordinator {
  static let scheduleSettle = Duration.seconds(3)
  static let noticeWait = Duration.seconds(3)

  func opensByItself(_ opening: String, within wait: Duration = noticeWait) async -> Bool {
    guard isForeground, session != nil else { return false }
    let (looked, look) = AsyncStream<Void>.makeStream()
    Task {
      await self.keepSchedule()
      look.finish()
    }
    let timer = Task {
      try? await Task.sleep(for: wait)
      look.finish()
    }
    for await _ in looked {}
    timer.cancel()
    return loadInboxLedger()?.contains(InboxLedger.tab(opening)) == true
  }

  func keepSchedule() async {
    let task = Task { [previous = scheduling] in
      await previous?.value
      await self.performSchedule()
    }
    scheduling = task
    await task.value
  }

  private func performSchedule() async {
    scheduleTimer?.cancel()
    scheduleTimer = nil
    guard pairing != nil else {
      scheduled = []
      await onScheduled?(ScheduledNotices())
      return
    }
    guard legacySettled, !isStopping, let session, let client = runtime.client else { return }
    let at = LocalTime(clock())
    guard let pages = try? await session.scheduled(at: at), self.session === session, !isStopping else { return }
    let here = pages.filter(\.isForHere)
    var due = here.filter(\.isDue)
    if isForeground, !due.isEmpty {
      let opened = await openOnce(due.map { received($0) }, client: client)
      if let handled = opened.handled {
        let done = Set(handled.map(\.key))
        do {
          try await session.answerSchedules(due.filter { done.contains($0.opening) }.map { AnsweredPage(key: $0.key, opens: $0.opens) }, at: at)
        } catch {
          Self.log.error("sync.scheduled.answer \(String(describing: CoreMapping.error(error)), privacy: .public)")
        }
        due.removeAll { done.contains($0.opening) }
      }
      if !opened.keys.isEmpty { onOpenedScheduled?(opened.keys) }
    }
    let waiting = here.filter { !$0.isDue }.compactMap(\.notice)
    let late = unnoticed(isForeground ? [] : due.compactMap(\.notice), waiting: waiting)
    let ahead = pages.filter { !$0.isDue }
    if ahead != scheduled { scheduled = ahead }
    await onScheduled?(ScheduledNotices(waiting: waiting, late: late, unanswered: Set(due.map(\.opening))))
    waitForNext(here.first { !$0.isDue }.flatMap { WallTime($0.opens) })
  }

  private func received(_ page: ScheduledPage) -> ReceivedTab {
    let from = view?.devices.first { $0.id == page.fromDeviceId && !$0.isCurrent }?.name ?? ""
    return ReceivedTab(
      key: page.opening, url: page.url, title: page.title, fromDevice: from, fromDeviceId: page.fromDeviceId, sentAtMs: 0,
      profileSyncId: page.profileSyncId)
  }

  private func unnoticed(_ due: [ScheduledNotice], waiting: [ScheduledNotice]) -> [ScheduledNotice] {
    guard !due.isEmpty || !waiting.isEmpty, var ledger = loadInboxLedger() else { return [] }
    let late = due.filter { !ledger.contains(InboxLedger.notice($0.opening)) && !ledger.contains(InboxLedger.tab($0.opening)) }
    let before = ledger
    ledger.remember((late + ScheduledNotices.nearest(waiting)).map { InboxLedger.notice($0.opening) })
    guard ledger == before || ledger.save(to: paths.inboxLedger) else { return [] }
    return late
  }

  private func waitForNext(_ next: WallTime?) {
    guard isForeground, let next else { return }
    let wait = max(0, next.date().timeIntervalSince(clock())) + 0.2
    keepSchedule(after: .seconds(wait))
  }

  func keepSchedule(after wait: Duration) {
    scheduleTimer?.cancel()
    scheduleTimer = Task { [weak self] in
      try? await Task.sleep(for: wait)
      guard !Task.isCancelled else { return }
      await self?.keepSchedule()
    }
  }

  func openScheduled(_ tap: ScheduledTap) async -> String? {
    guard let client = await runtime.openedClient() else { return nil }
    if let open = client.tabs.snapshot().open.first(where: { $0.receivedKey == tap.opening && !$0.isPrivate }) { return open.id }
    guard let validated = try? runtime.validateExternalUrl(tap.url, source: .sync), validated.kind == .web else { return nil }
    let request = { (received: Received?) in
      OpenRequest(
        url: validated.url, title: "", origin: .sent, isPrivate: false, after: nil, selecting: true, spaceId: tap.spaceID,
        received: received, pinnedKey: nil)
    }
    let first = (try? runtime.applyMobile(.open(request: request(Received(key: tap.opening, fromDevice: nil)))))?.opened
    guard let opened = first ?? (try? runtime.applyMobile(.open(request: request(nil))))?.opened else { return nil }
    Task {
      if (try? await client.checkpoint()) != nil, var ledger = self.loadInboxLedger() {
        ledger.remember([InboxLedger.tab(tap.opening)])
        ledger.save(to: self.paths.inboxLedger)
      }
      await self.keepSchedule()
    }
    return opened.id
  }

  func schedule(_ page: PageToOpenLater) async -> Bool {
    guard let session, page.opens > WallTime(clock()) else { return false }
    do {
      try await session.schedule(
        PageToSchedule(
          key: page.key ?? UUID().uuidString.lowercased(), isNew: page.key == nil, profileSyncId: page.profile, url: page.url,
          title: page.title, opens: page.opens.description, to: page.place.to))
    } catch {
      Self.log.error("sync.scheduled.save \(String(describing: CoreMapping.error(error)), privacy: .public)")
      return false
    }
    await keepSchedule()
    Task { await cycleNow() }
    return true
  }

  func cancelScheduled(_ page: PageToOpenLater) async -> Bool {
    guard let session, let key = page.key else { return false }
    do {
      try await session.cancelSchedule(key: key, profile: page.profile)
    } catch {
      Self.log.error("sync.scheduled.cancel \(String(describing: CoreMapping.error(error)), privacy: .public)")
      return false
    }
    await keepSchedule()
    Task { await cycleNow() }
    return true
  }

  var openLater: OpenLaterOffer? {
    guard let pairing, let view, !view.profiles.isEmpty else { return nil }
    let others = view.devices.filter { !$0.isCurrent && $0.canReceiveTabs }
    let able = others.filter(\.can.opensSchedules).map { OpenPlace(label: $0.name, to: [$0.id]) }
    let unable = others.filter { !$0.can.opensSchedules }.map(\.name)
    let here = OpenPlace(label: OpenPlace.hereLabel, to: [pairing.deviceId])
    return OpenLaterOffer(places: [.everywhere, here] + able, leftOut: unable.isEmpty ? nil : unable.formatted(.list(type: .and)))
  }

  var pagesToOpenLater: [PageToOpenLater] {
    let offer = openLater ?? OpenLaterOffer()
    return scheduled.compactMap { page in
      guard let opens = WallTime(page.opens) else { return nil }
      let place = offer.places.first { $0.to == page.to } ?? OpenPlace(label: names(of: page.to ?? []), to: page.to)
      return PageToOpenLater(key: page.key, profile: page.profileSyncId, url: page.url, title: page.title, opens: opens, place: place)
    }
  }

  private func names(of ids: [String]) -> String {
    ids.map { id in
      if id == pairing?.deviceId { return OpenPlace.hereLabel }
      return view?.devices.first { $0.id == id }?.name ?? OpenPlace.goneLabel
    }.formatted(.list(type: .and))
  }
}
