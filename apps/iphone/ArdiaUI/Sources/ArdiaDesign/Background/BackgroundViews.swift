import SwiftUI
#if canImport(UIKit)
import UIKit

private struct BackgroundSheet: UIViewRepresentable {
  let painter: BackgroundPainter
  let surface: BackgroundSurface
  var crop = CGRect(x: 0, y: 0, width: 1, height: 1)

  func makeUIView(context: Context) -> BackgroundSheetView {
    BackgroundSheetView()
  }

  func updateUIView(_ view: BackgroundSheetView, context: Context) {
    view.show(painter, surface, crop: crop)
  }

  static func dismantleUIView(_ view: BackgroundSheetView, coordinator: ()) {
    view.leave()
  }
}

private final class BackgroundSheetView: UIView {
  private var painter: BackgroundPainter?
  private var surface = BackgroundSurface.picture

  init() {
    super.init(frame: .zero)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
    layer.contentsGravity = .resize
    layer.magnificationFilter = .linear
    layer.minificationFilter = .linear
  }

  required init?(coder: NSCoder) { nil }

  func show(_ painter: BackgroundPainter, _ surface: BackgroundSurface, crop: CGRect) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    layer.contentsRect = crop
    CATransaction.commit()
    guard painter !== self.painter || surface != self.surface else { return }
    leave()
    self.painter = painter
    self.surface = surface
    painter.listen(self) { [weak self] in self?.refresh() }
  }

  func leave() {
    painter?.ignore(self)
    painter = nil
  }

  private func refresh() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    layer.contents = painter?.sheets[surface]
    CATransaction.commit()
  }
}
#else
private struct BackgroundSheet: View {
  let painter: BackgroundPainter
  let surface: BackgroundSurface
  var crop = CGRect(x: 0, y: 0, width: 1, height: 1)

  var body: some View {
    Color.clear
  }
}
#endif

public struct BackgroundStars: View {
  let stars: [NewTabBackground.Star]
  let scale: Double

  public init(_ stars: [NewTabBackground.Star], scale: Double = 1) {
    self.stars = stars
    self.scale = scale
  }

  public var body: some View {
    Canvas { context, size in
      for star in stars {
        let side = star.size * scale
        let dot = CGRect(x: star.across * size.width, y: star.down * size.height, width: side, height: side)
        context.fill(Path(ellipseIn: dot), with: .color(RGBA(NewTabBackgrounds.star, alpha: star.glow).color))
      }
    }
    .allowsHitTesting(false)
  }
}

public struct BackgroundFrost<S: InsettableShape>: View {
  let painter: BackgroundPainter
  let solid: Bool
  let shape: S
  @Environment(\.pixelLength) private var pixel

  public init(painter: BackgroundPainter, solid: Bool, shape: S) {
    self.painter = painter
    self.solid = solid
    self.shape = shape
  }

  public var body: some View {
    pane
      .clipShape(shape)
      .overlay { shape.strokeBorder(SemanticColor.border.color, lineWidth: pixel) }
      .background { shape.fill(.black).shadow(color: .black.opacity(0.25), radius: 12, y: 4) }
      .allowsHitTesting(false)
  }

  @ViewBuilder private var pane: some View {
    if solid {
      SemanticColor.panel.color
    } else {
      GeometryReader { proxy in
        BackgroundSheet(painter: painter, surface: .panel, crop: BackgroundCrop.crop(proxy.frame(in: .global), of: painter.look?.size))
      }
      .background(SemanticColor.panel.color)
    }
  }
}

nonisolated enum BackgroundCrop {
  static func crop(_ frame: CGRect, of screen: CGSize?) -> CGRect {
    guard let screen, screen.width > 0, screen.height > 0 else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
    return CGRect(
      x: frame.minX / screen.width, y: frame.minY / screen.height, width: frame.width / screen.width, height: frame.height / screen.height)
  }
}

public struct BackgroundPage: View {
  let painter: BackgroundPainter
  let background: NewTabBackground
  let barHeight: CGFloat

  @Environment(\.pixelLength) private var pixel

  public init(painter: BackgroundPainter, background: NewTabBackground, barHeight: CGFloat) {
    self.painter = painter
    self.background = background
    self.barHeight = barHeight
  }

  public var body: some View {
    let page = UnevenRoundedRectangle(bottomLeadingRadius: Radius.panel, bottomTrailingRadius: Radius.panel, style: .continuous)
    ZStack(alignment: .top) {
      SemanticColor.panel.color
      BackgroundSheet(painter: painter, surface: .ground)
      ZStack {
        BackgroundSheet(painter: painter, surface: .picture)
        BackgroundStars(background.stars)
        BackgroundSheet(painter: painter, surface: .shade)
      }
      .padding(.bottom, -barHeight)
      .clipShape(page)
      .overlay { page.strokeBorder(SemanticColor.border.color, lineWidth: pixel) }
      .background { page.fill(.black).shadow(color: .black.opacity(0.3), radius: 10, y: 3) }
      .padding(.bottom, barHeight)
    }
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }
}

public struct BackgroundThumbnail: View {
  let background: NewTabBackground
  @Environment(\.displayScale) private var scale
  @State private var picture: CGImage?

  private static var drawn: [String: CGImage] = [:]
  private nonisolated static let size = CGSize(width: 110, height: 176)
  public nonisolated static let ratio = size.width / size.height

  public init(_ background: NewTabBackground) {
    self.background = background
  }

  public var body: some View {
    ZStack {
      SemanticColor.field.color
      if let picture {
        Image(decorative: picture, scale: 1).resizable().interpolation(.medium)
        BackgroundStars(background.stars, scale: 0.5)
      }
    }
    .accessibilityHidden(true)
    .task(id: background.id) {
      if let drawn = Self.drawn[background.id] { return picture = drawn }
      guard let source = NewTabBackgrounds.source else { return }
      let image = await Self.draw(source, background.id, scale: scale)
      Self.drawn[background.id] = image
      picture = image
    }
  }

  @concurrent nonisolated private static func draw(_ source: any BackgroundSource, _ id: String, scale: Double) async -> CGImage? {
    source.scene(id, BackgroundFrame(size: size, scale: scale, seconds: NewTabBackgrounds.still), nil)?.picture.image
  }
}
