import ArdiaCoreKit
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import Foundation
import os

nonisolated extension TabStay {
  init(_ stay: Stay) {
    self =
      switch stay {
      case .gone: .gone
      case .pinned: .pinned
      case .unsaved: .unsaved
      case .call: .call
      case .download: .download
      case .program: .program
      case .shared: .shared
      }
  }

  var stay: Stay {
    switch self {
    case .gone: .gone
    case .pinned: .pinned
    case .unsaved: .unsaved
    case .call: .call
    case .download: .download
    case .program: .program
    case .shared: .shared
    }
  }
}

extension PageWorkScripts {
  init(_ scripts: UnsavedWorkScripts) {
    self.init(handler: scripts.handler, watch: scripts.watch, ask: scripts.ask)
  }
}

extension SyncCoordinator: DeviceTabsDesk {
  private var tabsProfile: ViewProfile? {
    let space = currentSpace()
    let profiles = view?.profiles ?? []
    return profiles.first { $0.syncId == space } ?? profiles.first(where: \.isDefault) ?? profiles.first
  }

  public var deviceTabs: [DeviceTabs] {
    guard session != nil, let profile = tabsProfile else { return [] }
    let takers = Set((view?.devices ?? []).filter { $0.can.takesCommands && !$0.isCurrent }.map(\.id))
    return profile.deviceTabs.filter { !$0.tabs.isEmpty }.map { device in
      let closing = closingThere[device.deviceId] ?? []
      return DeviceTabs(
        id: device.deviceId, name: device.deviceName.isEmpty ? TabNotice.anotherDevice : device.deviceName, isPhone: device.kind != .mac,
        pages: device.tabs.map { DeviceTabs.Page(url: $0.url, title: $0.title, isClosing: closing.contains($0.url)) },
        takesRequests: takers.contains(device.deviceId))
    }
  }

  private func nameOfDevice(_ id: String) -> String {
    view?.devices.first { $0.id == id && !$0.name.isEmpty }?.name ?? TabNotice.anotherDevice
  }

  private func say(_ notice: TabNotice) {
    tabNotice = notice
    onTabNotice?(notice)
  }

  public func bringTabs(from device: DeviceTabs) async {
    guard let session, let client = runtime.client, let profile = tabsProfile?.syncId else { return say(.failed) }
    do {
      let brought = try await session.bringTabs(from: device.id, profile: profile)
      runtime.forgetCachedTabs(of: client)
      guard brought.count > 0 else { return }
      say(.brought(Int(brought.count), device: device.name, closesThere: brought.isAsked))
      Task { await cycleNow() }
    } catch {
      Self.log.error("sync.tabs.bring \(String(describing: CoreMapping.error(error)), privacy: .public)")
      runtime.forgetCachedTabs(of: client)
      say(.failed)
    }
  }

  public func close(_ page: DeviceTabs.Page, on device: DeviceTabs) async {
    guard let session, let profile = tabsProfile?.syncId else { return say(.failed) }
    closingThere[device.id, default: []].insert(page.url)
    do {
      try await session.closeTabThere(url: page.url, on: device.id, profile: profile)
      say(.closing(device: device.name, host: ReadableHost.of(page.url) ?? page.url))
      Task { await cycleNow() }
    } catch {
      Self.log.error("sync.tabs.close \(String(describing: CoreMapping.error(error)), privacy: .public)")
      closingThere[device.id]?.remove(page.url)
      say(.failed)
    }
  }

  func tell(_ heard: [HeardBack]) {
    for answer in heard {
      closingThere[answer.deviceId]?.subtract(answer.pages)
      guard answer.verb != .place else { continue }
      let device = nameOfDevice(answer.deviceId)
      let isBring = answer.verb == .bring
      guard answer.answered else {
        say(.silent(device: device, wasBringing: isBring))
        continue
      }
      if let notice = TabNotice.answer(answer.stays.map(TabStay.init), device: device, wasBringing: isBring) { say(notice) }
    }
  }

  func doAsAsked() async -> Bool {
    guard isForeground, legacySettled, !isStopping, let session, let asked = try? await session.commandsToDo() else { return false }
    var hasAnswered = false
    for one in asked {
      let found = one.verb == .place ? [] : await look(at: one.tabIds)
      guard isForeground, self.session === session, !isStopping else { return hasAnswered }
      do {
        let now = clock().unixMilliseconds
        guard let answer = try runtime.changeTabs({ try $0.tabs.answerCommand(asked: one, found: found, nowMs: now) }) else { continue }
        hasAnswered = true
        if answer.closed > 0 { say(.closedHere(Int(answer.closed), device: nameOfDevice(one.fromDeviceId))) }
      } catch {
        Self.log.error("sync.tabs.answer \(String(describing: error), privacy: .public)")
      }
    }
    return hasAnswered
  }

  private func look(at tabs: [String]) async -> [FoundTab] {
    guard let reasonToKeep else { return [] }
    var found: [FoundTab] = []
    for id in tabs { found.append(FoundTab(id: id, stay: await reasonToKeep(id)?.stay)) }
    return found
  }
}
