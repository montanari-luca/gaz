import CoreGraphics
import Foundation
import Testing
@testable import ArdiaDesign

private final class DrawnFrames: BackgroundSource, @unchecked Sendable {
  private let lock = NSLock()
  private var frames: [(seconds: Double, glazes: Bool)] = []

  var drawn: [(seconds: Double, glazes: Bool)] { lock.withLock { frames } }

  func all() -> [NewTabBackground] { [] }

  func scene(_ id: String, _ frame: BackgroundFrame, _ glaze: BackgroundGlaze?) -> BackgroundScene? {
    lock.withLock { frames.append((frame.seconds, glaze != nil)) }
    let pixels = BackgroundPixels(width: 1, height: 1, bytes: Data([0, 0, 0, 255]))
    return BackgroundScene(picture: pixels, panel: glaze.map { _ in pixels }, ground: glaze.map { _ in pixels }, shade: glaze.map { _ in pixels })
  }

  func chosen(in choices: String?, space: String?) -> String? { nil }
  func choosing(_ id: String?, for space: String?, in choices: String?) -> String? { nil }
  func theme(matching id: String, from theme: String?, swatch: RGB) -> String? { nil }

  func settled(at count: Int) async throws {
    while drawn.count < count { try await Task.sleep(for: .milliseconds(1)) }
  }
}

@Suite(.serialized, .timeLimit(.minutes(1)))
struct NewTabBackgroundTests {
  private func look(_ id: String, _ kind: NewTabBackground.Kind) -> BackgroundLook {
    BackgroundLook(
      background: NewTabBackground(id: id, name: id, kind: kind, isDark: true), size: CGSize(width: 400, height: 800), scale: 3,
      glaze: BackgroundGlaze(dark: true, panel: .black, ground: [.black], shadeBelow: 0))
  }

  @Test(arguments: [
    (true, true, false, false, true),
    (false, true, false, false, false),
    (true, false, false, false, false),
    (true, true, true, false, false),
    (true, true, false, true, false),
  ])
  func `a background moves only while seen, in front, and with motion and power to spare`(
    visible: Bool, active: Bool, reduced: Bool, saving: Bool, runs: Bool
  ) {
    #expect(BackgroundMotion(isVisible: visible, isActive: active, reducesMotion: reduced, savesPower: saving).runs == runs)
  }

  @Test func `time away from the page never makes the picture jump`() {
    var clock = BackgroundClock(seconds: 10)
    clock.advance(to: 100)
    #expect(clock.seconds == 10)
    clock.advance(to: 100.04)
    #expect(abs(clock.seconds - 10.04) < 1e-9)
    clock.advance(to: 500)
    #expect(abs(clock.seconds - 10.14) < 1e-9)
    clock.rest()
    clock.advance(to: 900)
    #expect(abs(clock.seconds - 10.14) < 1e-9)
  }

  @Test func `a static background is drawn twice and then left alone`() async throws {
    let frames = DrawnFrames()
    let painter = BackgroundPainter(source: frames)
    BackgroundPainter.forgetKept()
    painter.show(look("still", .still), running: true)
    try await frames.settled(at: 2)
    try await Task.sleep(for: BackgroundPainter.tick * 3)
    #expect(frames.drawn.map(\.seconds) == [NewTabBackgrounds.still, NewTabBackgrounds.still])
    #expect(frames.drawn.map(\.glazes) == [true, false])
  }

  @Test func `a stopped animated background holds one frame`() async throws {
    let frames = DrawnFrames()
    let painter = BackgroundPainter(source: frames)
    BackgroundPainter.forgetKept()
    painter.show(look("moving", .animated), running: false)
    try await frames.settled(at: 1)
    try await Task.sleep(for: BackgroundPainter.tick * 3)
    #expect(frames.drawn.count == 1)
  }

  @Test func `an animated background keeps drawing until it is told to stop`() async throws {
    let frames = DrawnFrames()
    let painter = BackgroundPainter(source: frames)
    BackgroundPainter.forgetKept()
    painter.show(look("moving", .animated), running: true)
    try await frames.settled(at: 5)
    #expect(frames.drawn.prefix(5).map(\.glazes) == [true, false, false, false, true])
    painter.stop()
    try await Task.sleep(for: BackgroundPainter.tick)
    let stopped = frames.drawn.count
    try await Task.sleep(for: BackgroundPainter.tick * 3)
    #expect(frames.drawn.count == stopped)
  }

  @Test func `glass shows the part of the picture that lies behind it`() {
    let crop = BackgroundCrop.crop(CGRect(x: 100, y: 600, width: 200, height: 200), of: CGSize(width: 400, height: 800))
    #expect(crop == CGRect(x: 0.25, y: 0.75, width: 0.5, height: 0.25))
    #expect(BackgroundCrop.crop(.zero, of: nil) == CGRect(x: 0, y: 0, width: 1, height: 1))
  }
}
