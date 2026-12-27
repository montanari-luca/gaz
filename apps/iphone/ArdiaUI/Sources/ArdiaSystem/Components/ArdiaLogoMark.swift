import SwiftUI

public struct ArdiaLogoMark: View {
  public var outline: Bool

  public init(outline: Bool = true) {
    self.outline = outline
  }

  public var body: some View {
    Image(outline ? "LogoMarkOutlined" : "LogoMark", bundle: .module)
      .resizable()
      .aspectRatio(1, contentMode: .fit)
      .accessibilityHidden(true)
  }
}
