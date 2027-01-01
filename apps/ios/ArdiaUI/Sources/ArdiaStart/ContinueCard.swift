import ArdiaDesign
import ArdiaShell
import SwiftUI

struct ContinueCard: View {
  let page: PageToContinue
  var picture: BackgroundPainter?
  let open: () -> Void
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
  @Environment(\.colorSchemeContrast) private var contrast

  var body: some View {
    Button(action: open) {
      HStack(spacing: Spacing.small) {
        Image(systemName: page.symbol)
          .symbolRenderingMode(.monochrome)
          .textRole(.body)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
          .frame(width: FaviconSize.tile, height: FaviconSize.tile)
          .accessibilityHidden(true)
        VStack(alignment: .leading, spacing: Spacing.micro) {
          Text(page.heading)
            .textRole(.caption)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
          Text(page.title.isEmpty ? ReadableHost.of(page.url) ?? page.url : page.title)
            .textRole(.body)
            .foregroundStyle(SemanticColor.text.scheme.style)
        }
        .lineLimit(1)
        Spacer(minLength: Spacing.none)
      }
      .padding(Spacing.small)
      .contentShape(.rect(cornerRadius: Radius.card))
    }
    .buttonStyle(.ardiaRow)
    .background {
      let card = RoundedRectangle(cornerRadius: Radius.card)
      if let picture {
        BackgroundFrost(painter: picture, solid: reduceTransparency || contrast == .increased, shape: card)
      } else {
        card.fill(.regularMaterial)
      }
    }
    .accessibilityElement(children: .combine)
  }
}
