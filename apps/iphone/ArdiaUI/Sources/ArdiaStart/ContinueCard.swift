import ArdiaDesign
import ArdiaShell
import SwiftUI

struct ContinueCard: View {
  let page: PageToContinue
  let open: () -> Void

  var body: some View {
    Button(action: open) {
      HStack(spacing: Spacing.small) {
        Favicon(image: nil, pageURL: page.url, isPrivate: false, size: FaviconSize.tile)
        VStack(alignment: .leading, spacing: Spacing.micro) {
          Label(page.heading, systemImage: page.symbol)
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
