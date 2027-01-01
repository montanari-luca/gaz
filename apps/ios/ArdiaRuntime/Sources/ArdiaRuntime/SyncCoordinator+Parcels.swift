import ArdiaCoreKit
import ArdiaShell
import ArdiaSystem
import Foundation
import os

nonisolated extension CarryNotice {
  var notice: ParcelNotice {
    switch self {
    case .received(_, let from, let path): .file(from: from, name: URL(filePath: path).lastPathComponent)
    case .notReceived(_, let from, let name, let problem): .notReceived(from: from, name: name, why: DropCopy.text(problem))
    case .sent(let name, let to): .sent(name: name, to: to)
    case .notSent(let name, let problem): .notSent(name: name, why: DropCopy.text(problem))
    case .textNotSent(let problem): .notSent(name: nil, why: DropCopy.text(problem))
    }
  }
}

nonisolated enum DropCopy {
  static func text(_ problem: DropProblem) -> String {
    switch problem {
    case .needsRelay: ParcelCopy.needsRelay
    case .tooLarge: String(localized: "This file is over 100 MB, the most that can be sent.")
    case .notAFile: String(localized: "A folder can’t be sent. Compress it first.")
    case .unreadable: String(localized: "This file couldn’t be read.")
    case .noDevice: String(localized: "No device can receive this yet. Update Gaz there first.")
    case .unreachable: String(localized: "Your relay can’t be reached. This goes on once it can.")
    case .dayLimit: String(localized: "Your relay reached Cloudflare’s free daily limit. This goes on after midnight UTC.")
    case .full: String(localized: "Your relay is full. It gets room again as your devices receive what was sent.")
    case .refused: String(localized: "Your relay didn’t accept this file.")
    case .givenUp: String(localized: "Your relay couldn’t be reached for two days. Send it again.")
    case .setUpAnew: String(localized: "Sync was set up again before this was sent. Send it again.")
    case .lost: String(localized: "This file isn’t on your relay anymore. Send it again.")
    case .damaged: String(localized: "This file arrived damaged. Send it again.")
    case .expired: String(localized: "This file waited 7 days and was deleted from your relay. Send it again.")
    case .noSpace: String(localized: "There isn’t enough free space on this iPhone.")
    case .noFolder: String(localized: "This file couldn’t be saved in your downloads.")
    case .notNow: String(localized: "Sync isn’t ready yet. Try again in a moment.")
    case .textLost: String(localized: "The text couldn’t be read anymore. Send it again.")
    case .waited: String(localized: "It waited 7 days and couldn’t be sent. Send it again.")
    }
  }

  static func detail(_ parcel: ParcelView) -> String {
    let from = parcel.from ?? String(localized: "another device")
    let to = parcel.to.formatted(.list(type: .and))
    switch parcel.stage {
    case .moving(_, _, let waits?): return text(waits)
    case .moving: return parcel.to.isEmpty ? String(localized: "Receiving from \(from)") : String(localized: "Sending to \(to)")
    case .here: return String(localized: "From \(from)")
    case .failed(let problem): return text(problem)
    }
  }
}

nonisolated extension ParcelItem {
  init(_ parcel: ParcelView, profile: String) {
    let stage: Stage =
      switch parcel.stage {
      case .moving(let done, let parts, _): .moving(parts > 0 ? Double(done) / Double(parts) : nil)
      case .here: .here
      case .failed: .failed
      }
    let text = parcel.text.flatMap { $0.isEmpty ? nil : $0 }
    self.init(
      id: parcel.id, profile: profile, title: text.map(ParcelCopy.oneLine) ?? parcel.fileName.map { shownFileName(name: $0) } ?? "",
      detail: DropCopy.detail(parcel), text: text, stage: stage)
  }
}

extension SyncCoordinator {
  var parcelPlaces: ParcelPlaces? {
    paths.downloads.map { ParcelPlaces(shelf: paths.sync.path(percentEncoded: false), downloads: $0.path(percentEncoded: false)) }
  }

  private var parcelProfile: String {
    let space = currentSpace()
    let profiles = view?.profiles ?? []
    return (profiles.first { $0.syncId == space } ?? profiles.first(where: \.isDefault) ?? profiles.first)?.syncId ?? ""
  }

  func tell(_ texts: [ArrivedText], unsent: [CarryNotice]) {
    guard !texts.isEmpty || !unsent.isEmpty else { return }
    onParcels?(texts.map { .text(key: $0.key, from: $0.fromDevice, text: $0.text) } + unsent.map(\.notice))
  }

  func carryParcels() {
    guard session != nil, !isStopping else { return }
    guard carrying == nil else {
      carriesAgain = true
      return
    }
    watchParcels()
    carrying = Task {
      var published = false
      repeat {
        carriesAgain = false
        published = await carryOnce() || published
      } while carriesAgain && !Task.isCancelled
      carrying = nil
      if published, isForeground { Task { await cycleNow() } }
      return published
    }
  }

  private func carryOnce() async -> Bool {
    guard let session else { return false }
    session.resumeParcels()
    let shared = (try? await session.collectSharedParcels()) ?? SharedParcels(sent: 0, waiting: 0, problems: [])
    if !shared.problems.isEmpty { onParcels?(shared.problems.map { .notSent(name: "", why: DropCopy.text($0)) }) }
    await loadParcels()
    async let out = session.carryParcelsOut()
    async let `in` = session.carryParcelsIn()
    let notices = ((try? await out) ?? []) + ((try? await `in`) ?? [])
    if !notices.isEmpty { onParcels?(notices.map(\.notice)) }
    await loadParcels()
    return shared.sent > 0 || !notices.isEmpty
  }

  func carryParcels(until ends: ContinuousClock.Instant) async {
    guard session != nil, ends > .now, !Task.isCancelled else { return }
    carryParcels()
    let timer = Task {
      try? await Task.sleep(until: ends)
      guard !Task.isCancelled else { return }
      self.pauseParcels()
    }
    let published = await carrying?.value == true
    timer.cancel()
    let left = ends - .now
    guard published, left > .seconds(3), !Task.isCancelled else { return }
    await cycleNow(deadline: left)
  }

  func pauseParcels() {
    carriesAgain = false
    session?.pauseParcels()
  }

  func finishSendingInBackground() {
    guard session != nil || isStarting else { return }
    background.run(named: "parcels") { [weak self] in
      await withTaskCancellationHandler {
        await self?.finishSending()
      } onCancel: {
        Task { @MainActor in self?.pauseParcels() }
      }
    }
  }

  private func finishSending() async {
    if isStarting { await start() }
    var published = await carrying?.value == true
    guard let session, !Task.isCancelled else { return }
    if (try? await session.hasParcelsToSend()) == true, !Task.isCancelled {
      carryParcels()
      _ = await carrying?.value
      published = true
    }
    guard published, !Task.isCancelled else { return }
    await cycleNow(deadline: .seconds(10))
  }

  func tryParcelsAgain() {
    session?.tryParcelsAgainNow()
    carryParcels()
  }

  public func syncAsAsked() async {
    session?.tryParcelsAgainNow()
    await cycleNow()
  }

  func deleteParcels() {
    syncForgetParcels(shelf: paths.sync.path(percentEncoded: false), group: paths.appGroupSystem?.path(percentEncoded: false))
    parcels = []
  }

  func loadParcels() async {
    guard let session, let next = try? await session.parcels(), self.session === session, !isStopping else { return }
    if next != parcels { parcels = next }
  }

  private func watchParcels() {
    guard parcelWatch == nil else { return }
    parcelWatch = Task { [weak self, events = runtime.events()] in
      for await event in events where event == .parcelsChanged || event == .resync { await self?.loadParcels() }
    }
  }
}

extension SyncCoordinator: ParcelDesk {
  public var sendOffer: SendOffer? {
    let profile = parcelProfile
    guard pairing != nil, let view, let parcels = parcels.first(where: { $0.profileSyncId == profile }) else { return nil }
    let others = view.devices.filter { !$0.isCurrent && $0.canReceiveTabs }
    let devices = view.devices.filter { parcels.takers.contains($0.id) }.map { OpenPlace(label: $0.name, to: [$0.id]) }
    return SendOffer(
      devices: devices, leftOut: others.filter { !parcels.takers.contains($0.id) }.map(\.name), takesFiles: parcels.takesFiles)
  }

  public var parcelItems: [ParcelItem] {
    parcels.flatMap { profile in profile.items.map { (at: $0.atMs, item: ParcelItem($0, profile: profile.profileSyncId)) } }
      .sorted { $0.at > $1.at }
      .map(\.item)
  }

  public func share(_ parcel: ParcelToShare, to place: OpenPlace) async -> String? {
    guard let session else { return DropCopy.text(.notNow) }
    let what: Enclosure
    var scoped: URL?
    switch parcel {
    case .text(let text): what = .text(text: text)
    case .file(let url, let name):
      if url.startAccessingSecurityScopedResource() { scoped = url }
      what = .file(path: url.path(percentEncoded: false), name: name)
    }
    defer { scoped?.stopAccessingSecurityScopedResource() }
    do {
      let parcel = ParcelToSend(profileSyncId: parcelProfile, to: place.to, what: what, handedOver: nil)
      if let problem = try await session.send(parcel) { return DropCopy.text(problem) }
    } catch {
      Self.log.error("sync.parcel.send \(String(describing: CoreMapping.error(error)), privacy: .public)")
      return DropCopy.text(.notNow)
    }
    await loadParcels()
    carryParcels()
    Task { await cycleNow() }
    return nil
  }

  public func forget(_ item: ParcelItem) {
    forget([(item.profile, item.id)])
  }

  public func forgetReceived() {
    forget(parcels.map { ($0.profileSyncId, nil) })
  }

  private func forget(_ items: [(profile: String, id: String?)]) {
    Task {
      for item in items { _ = try? await session?.forgetParcel(item.id, profile: item.profile) }
      await loadParcels()
      carryParcels()
    }
  }

  func receivedText(_ key: String) async -> (from: String?, text: String)? {
    await sessionOpens()
    if let known = knownText(key) { return known }
    await loadParcels()
    return knownText(key)
  }

  private func knownText(_ key: String) -> (from: String?, text: String)? {
    let item = parcels.lazy.flatMap(\.items).first { $0.id == key }
    return item.flatMap { item in item.text.map { (item.from, $0) } }
  }

  private func sessionOpens() async {
    guard session == nil else { return }
    Task {
      await start()
      sessionOpened()
    }
    await withCheckedContinuation { waitsForSession.append($0) }
  }

  func sessionOpened() {
    let waits = waitsForSession
    waitsForSession = []
    for wait in waits { wait.resume() }
  }
}
