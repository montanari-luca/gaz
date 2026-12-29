#if os(iOS)
import ArdiaDesign
import SwiftUI

public struct OpenLaterSheet: View {
  private let page: PageToOpenLater
  private let offer: OpenLaterOffer
  private let save: (PageToOpenLater) -> Void
  private let cancelPage: (() -> Void)?
  @State private var opens: Date
  @State private var place: OpenPlace
  @State private var isPast = false
  @Environment(\.dismiss) private var dismiss

  public init(
    page: PageToOpenLater, offer: OpenLaterOffer, save: @escaping (PageToOpenLater) -> Void, cancelPage: (() -> Void)? = nil
  ) {
    self.page = page
    self.offer = offer.offering(page.place)
    self.save = save
    self.cancelPage = cancelPage
    _opens = State(initialValue: page.opens.date())
    _place = State(initialValue: page.place)
  }

  private var isEditing: Bool { page.key != nil }

  public var body: some View {
    NavigationStack {
      Form {
        Section {
          DatePicker(String(localized: "Day"), selection: $opens, in: Date.now.addingTimeInterval(-60)...Date.now.addingTimeInterval(OpenLater.farthest), displayedComponents: .date)
          DatePicker(String(localized: "Time"), selection: $opens, displayedComponents: .hourAndMinute)
          Picker(String(localized: "Open on"), selection: $place) {
            ForEach(offer.places) { Text($0.label).tag($0) }
          }
        } footer: {
          Text(isPast ? OpenLater.past : OpenLater.note(offer, place: place))
            .textRole(.tiny)
            .foregroundStyle(isPast ? SemanticColor.destructive.scheme.style : SemanticColor.supporting.scheme.style)
        }
        if let cancelPage {
          Section {
            Button(String(localized: "Cancel Scheduled Page"), role: .destructive) {
              cancelPage()
              dismiss()
            }
          }
        }
      }
      .navigationTitle(isEditing ? String(localized: "Edit Scheduled Page") : String(localized: "Open Later"))
      .navigationSubtitle(OpenLater.label(url: page.url, title: page.title))
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(String(localized: "Cancel"), role: .cancel) { dismiss() }
        }
        ToolbarItem(placement: .confirmationAction) {
          Button(isEditing ? String(localized: "Save") : String(localized: "Schedule"), action: finish)
        }
      }
      .onChange(of: opens) { isPast = false }
    }
    .presentationDetents([.medium, .large])
  }

  private func finish() {
    var page = page
    page.opens = WallTime(opens)
    page.place = place
    guard page.opens > WallTime(.now) else {
      isPast = true
      return
    }
    save(page)
    dismiss()
  }
}
#endif
