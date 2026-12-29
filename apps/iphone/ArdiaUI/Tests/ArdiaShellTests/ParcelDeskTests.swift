import ArdiaShell
import Foundation
import Testing

struct ParcelDeskTests {
  static let mac = OpenPlace(label: "MacBook Pro", to: ["mac-1"])
  static let pad = OpenPlace(label: "iPad", to: ["pad-1"])

  @Test func allDevicesIsOfferedWhenThereIsMoreThanOne() throws {
    #expect(SendOffer(devices: [], leftOut: ["Old Mac"], takesFiles: true) == nil)
    let one = try #require(SendOffer(devices: [Self.mac], leftOut: [], takesFiles: true))
    #expect(one.places == [Self.mac] && ParcelCopy.note(one, place: Self.mac) == nil)
    let two = try #require(SendOffer(devices: [Self.mac, Self.pad], leftOut: [], takesFiles: true))
    #expect(two.places == [.everywhere, Self.mac, Self.pad])
  }

  @Test func aDeviceThatCanNotTakeOneIsNamedOnlyWhenAllAreChosen() throws {
    let offer = try #require(SendOffer(devices: [Self.mac], leftOut: ["Old Mac"], takesFiles: true))
    #expect(ParcelCopy.note(offer, place: .everywhere) == "Not available yet on Old Mac.")
    #expect(ParcelCopy.note(offer, place: Self.mac) == nil)
    let folder = try #require(SendOffer(devices: [Self.mac], leftOut: ["Old Mac"], takesFiles: false))
    #expect(ParcelCopy.note(folder, place: Self.mac) == ParcelCopy.needsRelay)
  }

  @Test func onlyATextThatIsOneWebLinkIsCopiedAsALink() {
    #expect(ReceivedText.link(in: " https://a.example/x?utm_source=b\n")?.host() == "a.example")
    for text in ["see https://a.example/", "https://a.example/ https://b.example/", "javascript:alert(1)", "file:///etc/passwd", "https://", "a.example", ""] {
      #expect(ReceivedText.link(in: text) == nil, "\(text)")
    }
  }

  @Test func aLongTextIsShownAsOneShortLine() {
    #expect(ParcelCopy.oneLine("two\n\n  lines ") == "two lines")
    let shown = ParcelCopy.oneLine(String(repeating: "ab ", count: 1000))
    #expect(shown.count == ParcelCopy.oneLineLimit + 1 && shown.hasSuffix("…"))
  }
}
