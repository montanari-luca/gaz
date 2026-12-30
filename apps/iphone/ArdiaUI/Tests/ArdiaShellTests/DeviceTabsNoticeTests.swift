import Testing
@testable import ArdiaShell

@Suite struct DeviceTabsNoticeTests {
  private func answer(_ stays: [TabStay], bringing: Bool = false) -> [String]? {
    TabNotice.answer(stays, device: "Mac", wasBringing: bringing).map { [$0.title, $0.detail] }
  }

  @Test func anAnswerSaysWhatHappenedInTheMacsWords() {
    #expect(answer([]) == ["Closed a Tab on Mac", "It’s in Recently Closed there"])
    #expect(answer([.gone]) == ["Nothing to Close on Mac", "Already closed, or showing another page"])
    #expect(answer([.pinned]) == ["Mac Kept a Tab Open", "Pinned there"])
    #expect(answer([.gone, .shared]) == ["Mac Kept a Tab Open", "All open tabs are synced there"])
    #expect(answer([.call, .unsaved, .call]) == ["Mac Kept 3 Tabs Open", "May have unsaved changes · Using the camera, microphone or screen"])
  }

  @Test func bringingEverythingSaysNothingMore() {
    #expect(answer([], bringing: true) == nil)
    #expect(answer([.gone, .gone], bringing: true) == nil)
    #expect(answer([.gone, .download], bringing: true) == ["Mac Kept a Tab Open", "Downloading a file"])
  }

  @Test func theOtherNoticesUseTheMacsWords() {
    let words = { (notice: TabNotice) in [notice.title, notice.detail] }
    #expect(words(.closing(device: "Mac", host: "a.test")) == ["Closing a Tab on Mac", "a.test"])
    #expect(words(.brought(1, device: "Mac", closesThere: true)) == ["Brought a Tab from Mac", "They close there once they’re safe here"])
    #expect(words(.brought(4, device: "Mac", closesThere: false)) == ["Brought 4 Tabs from Mac", "They stay open there too"])
    #expect(words(.silent(device: "Mac", wasBringing: false)) == ["Mac Didn’t Answer", "The tab may still be open there"])
    #expect(words(.silent(device: "Mac", wasBringing: true)) == ["Mac Didn’t Answer", "Its tabs may still be open there too"])
    #expect(words(.closedHere(1, device: "Mac")) == ["Mac Closed a Tab Here", "Find them in Recently Closed"])
    #expect(words(.closedHere(2, device: "Mac")) == ["Mac Closed 2 Tabs Here", "Find them in Recently Closed"])
    #expect(DeviceTabs.bring == "Bring These Tabs Here")
  }

  @Test func onlyATabItsDeviceCanCloseOffersToClose() {
    var device = DeviceTabs(id: "a", name: "Mac", isPhone: false, pages: [], takesRequests: true)
    let page = DeviceTabs.Page(url: "https://a.test/", title: "A")
    #expect(device.canClose(page) && device.note == nil)
    #expect(!device.canClose(DeviceTabs.Page(url: "https://a.test/", title: "A", isClosing: true)))
    device.takesRequests = false
    #expect(!device.canClose(page))
    #expect(device.note == "Mac can’t close tabs for you yet, so tabs you bring here stay open there too.")
  }
}
