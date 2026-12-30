import ArdiaSystem
import Foundation
import Testing

struct ShareInputTests {
  let gate = SwiftLinkGate()

  @Test func safariPageResultBecomesThePageWithItsTitle() {
    let item = ShareInput.resolve([.page(url: "https://user:pw@en.wikipedia.org/wiki/Lisbon", title: "Lisbon - Wikipedia")], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.link == CheckedLink(url: "https://en.wikipedia.org/wiki/Lisbon", host: "en.wikipedia.org"))
    #expect(item.title == "Lisbon - Wikipedia")
  }

  @Test(arguments: ["javascript:alert(1)", "file:///etc/passwd", "data:text/html,hi", "blob:https://a.example/x", "vbscript:x", "about:blank"])
  func refusedSchemesAreReported(text: String) {
    let item = ShareInput.resolve([.url(text)], contextTitle: "", source: .shareExtension, gate: gate)
    guard case .refused(let scheme) = item.content else {
      Issue.record("expected refused, got \(item.content)")
      return
    }
    #expect(text.hasPrefix(scheme + ":"))
  }

  @Test func refusedSchemeTypedAsTextIsReported() {
    let item = ShareInput.resolve([.text("  javascript:alert(1)")], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.content == .refused(scheme: "javascript"))
  }

  @Test func plainTextWithoutLinksIsATextToSend() {
    let item = ShareInput.resolve([.text("just some words"), .text(" \n")], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.content == .parcels([.text("just some words")]))
    #expect(ShareInput.resolve([.text(" \n")], contextTitle: "", source: .shareExtension, gate: gate).content == .nothing)
  }

  @Test func filesAreSentUnlessAPageCameWithThem() {
    let file = ShareInput.Loaded.file(name: "a.pdf", provider: 1)
    let alone = ShareInput.resolve([.text("a caption"), file], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(alone.content == .parcels([.file(name: "a.pdf", provider: 1)]))
    let page = ShareInput.resolve([.url("https://a.example/"), file], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(page.link?.host == "a.example" && page.parcels.isEmpty)
    let refused = ShareInput.resolve([.url("javascript:alert(1)"), file], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(refused.content == .refused(scheme: "javascript"))
  }

  @Test func textWithOneLinkUsesTheRestAsTitle() {
    let item = ShareInput.resolve([.text("Read this https://example.com/story")], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.link?.url == "https://example.com/story")
    #expect(item.title == "Read this")
  }

  @Test func severalLinksAreCappedAtTen() {
    let text = (1...14).map { "https://site\($0).example/" }.joined(separator: " ")
    let item = ShareInput.resolve([.text(text)], contextTitle: "", source: .shareExtension, gate: gate)
    guard case .links(let links) = item.content else {
      Issue.record("expected links")
      return
    }
    #expect(links.count == ShareInput.linkLimit)
    #expect(links.first?.host == "site1.example")
  }

  @Test func duplicateLinksCollapse() {
    let item = ShareInput.resolve([.url("https://a.example/"), .url("https://a.example/")], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.link?.url == "https://a.example/")
  }

  @Test func overlongURLIsRefused() {
    let long = "https://a.example/" + String(repeating: "a", count: LinkRules.longestLink)
    let item = ShareInput.resolve([.url(long)], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.link == nil)
  }

  @Test func titlesAreCappedAt300() {
    let item = ShareInput.resolve([.page(url: "https://a.example/", title: String(repeating: "t", count: 2000))], contextTitle: "", source: .shareExtension, gate: gate)
    #expect(item.title.count == LinkRules.longestTitle)
  }

  @Test func contextTitleIsUsedWhenThePageHasNone() {
    let item = ShareInput.resolve([.url("https://a.example/")], contextTitle: "From Notes", source: .shareExtension, gate: gate)
    #expect(item.title == "From Notes")
  }

  @Test func rawTextOverOneMebibyteIsDropped() {
    #expect(ShareInput.text(from: String(repeating: "a", count: ShareInput.rawTextLimit + 1)) == nil)
  }

  @Test func aLongTextIsSentWholeAndSearchedForLinksOnlyAtItsStart() throws {
    let long = String(repeating: "é", count: ShareInput.textLimit)
    #expect(ShareInput.text(from: long) == .text(long))
    let late = String(repeating: "a ", count: ShareInput.textLimit) + "https://late.example/"
    #expect(ShareInput.resolve([.text(late)], contextTitle: "", source: .shareExtension, gate: gate).content == .parcels([.text(late)]))
    let text = ShareInput.prefix(long, bytes: ShareInput.textLimit)
    #expect(text.utf8.count <= ShareInput.textLimit)
    #expect(text.utf8.count >= ShareInput.textLimit - 1)
    #expect(text.allSatisfy { $0 == "é" })
  }

  @Test func preprocessingResultsAreReadDefensively() {
    #expect(ShareInput.page(from: ["other": 1]) == nil)
    #expect(ShareInput.page(from: [ShareInput.preprocessingKey: ["url": 5]]) == nil)
    let long = String(repeating: "a", count: LinkRules.longestLink + 1)
    #expect(ShareInput.page(from: [ShareInput.preprocessingKey: ["url": long]]) == nil)
    #expect(ShareInput.page(from: [ShareInput.preprocessingKey: ["url": "https://a.example/"]]) == .page(url: "https://a.example/", title: ""))
  }

  @Test func theGateSeesTheMatchingSource() {
    struct SourceRecorder: ExternalLinkGate {
      let expected: ExternalSource
      func check(_ text: String, source: ExternalSource) -> CheckedLink? {
        source == expected ? CheckedLink(cleaning: text) : nil
      }
    }
    let item = ShareInput.resolve([.url("https://a.example/")], contextTitle: "", source: .actionExtension, gate: SourceRecorder(expected: .actionExtension))
    #expect(item.link != nil)
  }
}
