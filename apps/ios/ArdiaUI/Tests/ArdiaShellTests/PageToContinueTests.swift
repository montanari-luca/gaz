import ArdiaDesign
import Foundation
import Testing
@testable import ArdiaShell

@Suite struct PageToContinueTests {
  @Test func carryingOnShowsTheOpenTabOrOpensOneAndNeverASchemeOtherThanTheWeb() throws {
    let model = AppModel(core: PreviewCoreServices.demo(), toastClock: ManualClock())
    let before = model.tabs.tabs
    let other = try #require(before.first { $0.id != model.tabs.selectedId && !$0.isPrivate })
    model.carryOn(with: PageToContinue(device: "Mac", isPhone: false, url: other.url, title: "", tabID: other.id))
    #expect(model.tabs.selectedId == other.id && model.tabs.tabs.count == before.count)

    for url in ["javascript:alert(1)", "file:///etc/passwd", "tel:+123"] {
      model.carryOn(with: PageToContinue(device: "Mac", isPhone: false, url: url, title: ""))
    }
    #expect(model.tabs.selectedId == other.id && model.tabs.tabs.count == before.count)

    model.carryOn(with: PageToContinue(device: "Mac", isPhone: false, url: "https://story.example/", title: "A story", tabID: "gone"))
    #expect(model.tabs.tabs.count == before.count + 1)
    #expect(model.tabs.tabs.first { $0.id == model.tabs.selectedId }?.url == "https://story.example/")
  }
}
