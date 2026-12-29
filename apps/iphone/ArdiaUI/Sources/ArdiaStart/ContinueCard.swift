import ArdiaDesign
import ArdiaShell
import SwiftUI

struct ContinueCard: View {
  let page: PageToContinue
  let open: () -> Void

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
    .background(.regularMaterial, in: .rect(cornerRadius: Radius.card))
    .accessibilityElement(children: .combine)
  }
}
