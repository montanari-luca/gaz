import CoreGraphics
import Foundation
import Observation

nonisolated public struct BackgroundLook: Hashable, Sendable {
  public var background: NewTabBackground
  public var size: CGSize
  public var scale: Double
  public var glaze: BackgroundGlaze

  public init(background: NewTabBackground, size: CGSize, scale: Double, glaze: BackgroundGlaze) {
    self.background = background
    self.size = size
    self.scale = scale
    self.glaze = glaze
  }
}

nonisolated enum BackgroundSurface: Hashable, Sendable {
  case picture, panel, ground, shade
}

nonisolated struct BackgroundClock: Hashable, Sendable {
  static let longestStep = 0.1
  private(set) var seconds: Double
  private var last: Double?

  init(seconds: Double) {
    self.seconds = seconds
  }

  mutating func advance(to now: Double) {
    if let last { seconds += min(max(now - last, 0), Self.longestStep) }
    last = now
  }

  mutating func rest() {
    last = nil
  }
}

@Observable
public final class BackgroundPainter {
  typealias Sheets = [BackgroundSurface: CGImage]

  nonisolated static let tick: Duration = .milliseconds(40)
  nonisolated static let drawsPerGlaze = 4
  nonisolated static let previewSide = 96

  @ObservationIgnored private static var clock = BackgroundClock(seconds: NewTabBackgrounds.still)
  @ObservationIgnored private static var kept: (look: BackgroundLook, sheets: Sheets)?

  public private(set) var look: BackgroundLook?
  @ObservationIgnored private(set) var sheets: Sheets = [:]
  @ObservationIgnored private var runs = false
  @ObservationIgnored private var work: Task<Void, Never>?
  @ObservationIgnored private var listeners: [ObjectIdentifier: () -> Void] = [:]
  @ObservationIgnored private let source: (any BackgroundSource)?

  public init(source: (any BackgroundSource)? = NewTabBackgrounds.source) {
    self.source = source
  }

  public static func forgetKept() {
    kept = nil
  }

  public func show(_ next: BackgroundLook, running: Bool) {
    let moves = running && next.background.kind == .animated
    guard next != look || moves != runs else { return }
    let changed = next != look
    if changed {
      if let kept = Self.kept, kept.look.background == next.background, kept.look.glaze == next.glaze {
        take(kept.sheets)
      } else if look?.background != next.background {
        sheets = [:]
      }
      look = next
    }
    runs = moves
    work?.cancel()
    guard changed || moves else { return }
    work = next.background.kind == .animated ? animate(next, moving: moves) : settle(next)
  }

  public func stop() {
    work?.cancel()
    work = nil
    runs = false
    look = nil
  }

  func listen(_ listener: AnyObject, _ refresh: @escaping () -> Void) {
    listeners[ObjectIdentifier(listener)] = refresh
    refresh()
  }

  func ignore(_ listener: AnyObject) {
    listeners[ObjectIdentifier(listener)] = nil
  }

  private func take(_ drawn: Sheets) {
    sheets.merge(drawn) { _, new in new }
    for refresh in listeners.values { refresh() }
  }

  private func settle(_ look: BackgroundLook) -> Task<Void, Never>? {
    if let kept = Self.kept, kept.look == look { return nil }
    guard let source else { return nil }
    return Task { [weak self] in
      for side in [Self.previewSide, nil] {
        let frame = BackgroundFrame(size: look.size, scale: look.scale, seconds: NewTabBackgrounds.still, longestSide: side)
        let drawn = await Self.draw(source, look, frame, glazes: side != nil)
        guard !Task.isCancelled, let self, let drawn else { return }
        self.take(drawn)
      }
      guard let self else { return }
      Self.kept = (look, self.sheets)
    }
  }

  private func animate(_ look: BackgroundLook, moving: Bool) -> Task<Void, Never>? {
    guard let source else { return nil }
    if moving { Self.clock.rest() }
    return Task { [weak self] in
      var draws = 0
      repeat {
        if moving { Self.clock.advance(to: ProcessInfo.processInfo.systemUptime) }
        let frame = BackgroundFrame(size: look.size, scale: look.scale, seconds: Self.clock.seconds)
        let drawn = await Self.draw(source, look, frame, glazes: draws % Self.drawsPerGlaze == 0)
        guard !Task.isCancelled, let drawn, let self else { return }
        self.take(drawn)
        Self.kept = (look, self.sheets)
        draws += 1
        guard moving else { return }
        try? await Task.sleep(for: Self.tick)
      } while !Task.isCancelled
    }
  }

  @concurrent nonisolated private static func draw(
    _ source: any BackgroundSource, _ look: BackgroundLook, _ frame: BackgroundFrame, glazes: Bool
  ) async -> Sheets? {
    guard let scene = source.scene(look.background.id, frame, glazes ? look.glaze : nil) else { return nil }
    var sheets: Sheets = [:]
    sheets[.picture] = scene.picture.image
    sheets[.panel] = scene.panel?.image
    sheets[.ground] = scene.ground?.image
    sheets[.shade] = scene.shade?.image
    return sheets
  }

  isolated deinit {
    work?.cancel()
  }
}
