import ArdiaDesign
import ArdiaShell
import Foundation
import Testing

struct OpenLaterTests {
  let rome = TimeZone(identifier: "Europe/Rome") ?? .gmt

  @Test(arguments: ["2026-12-29T06:00", "2024-02-29T23:59", "0999-01-01T00:00"])
  func aWallTimeKeepsItsText(text: String) throws {
    let time = try #require(WallTime(text))
    #expect(time.description == text)
    #expect(WallTime(time.date(in: rome), in: rome) == time)
  }

  @Test(arguments: [
    "", "2026-12-29", "2026-12-29T6:00", "2026-13-01T06:00", "2026-02-30T06:00", "2026-12-29T24:00", "2026-12-29T06:60", "2026-12-29T06:00Z",
    "+026-12-29T06:00", "2026-12-29 06:00", "2026T12-29:06-00",
  ])
  func aWallTimeRefusesOtherText(text: String) {
    #expect(WallTime(text) == nil)
  }

  @Test func aTimeTheClockSkipsStillComes() throws {
    let skipped = try #require(WallTime("2026-03-29T02:30"))
    let before = try #require(WallTime("2026-03-29T01:59")).date(in: rome)
    #expect(skipped.date(in: rome) > before && skipped.date(in: rome).timeIntervalSince(before) < 2 * 60 * 60)
  }

  @Test func aDraftOpensTomorrowMorningEverywhere() throws {
    let now = try #require(WallTime("2026-12-31T23:30")).date(in: rome)
    let draft = OpenLater.draft(url: "https://docs.example/", title: "Docs", now: now, timeZone: rome)
    #expect(draft.opens == WallTime("2027-01-01T06:00") && draft.place == .everywhere && draft.key == nil)
  }

  @Test func theNoteNamesDevicesThatCantOpenIt() {
    let offer = OpenLaterOffer(places: [.everywhere], leftOut: "Pixel")
    #expect(OpenLater.note(offer, place: .everywhere).contains("Pixel"))
    #expect(OpenLater.note(offer, place: OpenPlace(label: "Mac", to: ["mac"])) == OpenLater.clocks)
    let gone = OpenPlace(label: OpenPlace.goneLabel, to: ["old"])
    #expect(offer.offering(gone).places == [.everywhere, gone])
    #expect(offer.offering(.everywhere) == offer)
  }

  @Test func aPageWithoutATitleShowsItsHost() {
    #expect(OpenLater.label(url: "https://www.example.com/a", title: "  ") == "example.com")
    #expect(OpenLater.label(url: "https://www.example.com/a", title: " A ") == "A")
  }
}
