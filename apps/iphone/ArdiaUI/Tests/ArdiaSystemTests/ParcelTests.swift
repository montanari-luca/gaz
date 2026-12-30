@testable import ArdiaSystem
import Foundation
import Synchronization
import Testing
import UniformTypeIdentifiers
import UserNotifications

struct ParcelTests {
  static let phone = SystemTaker(id: "phone-2", name: "iPhone", isPhone: true)
  static let mac = SystemTaker(id: "mac-1", name: "MacBook Pro", isPhone: false)
  static let text = SharedItem(content: .parcels([.text("two\nlines")]))
  static let file = SharedItem(content: .parcels([.file(name: "a.pdf", provider: 0)]))

  final class Left {
    var parcels: [[SharedParcel]] = []
    var to: [[String]?] = []
    var signals = 0
    var failure: ParcelFailure?
  }

  static func model(_ takers: SystemTakers, _ item: SharedItem, _ left: Left, isSynced: Bool = true) async -> ShareSheetModel {
    let model = ShareSheetModel(
      outbox: RecordingOutbox(), recentsStore: MemoryRecents(), open: { _ in false }, finish: {}, cancel: {},
      signal: { left.signals += 1 },
      leave: { parcels, to throws(ParcelFailure) in
        if let failure = left.failure { throw failure }
        left.parcels.append(parcels)
        left.to.append(to)
      },
      nowMs: { 1_000_000 }, dismissDelay: .seconds(3600))
    model.show(item, snapshot: SystemSnapshot(isSyncEnabled: isSynced, takers: takers))
    return model
  }

  static func letters(in folder: URL) throws -> [(name: String, letter: ParcelLetter, content: Data)] {
    let parcels = folder.appending(path: "Parcels")
    let names = (try? FileManager.default.contentsOfDirectory(atPath: parcels.path(percentEncoded: false))) ?? []
    return try names.sorted().map { name in
      let place = parcels.appending(path: name)
      let letter = try JSONDecoder().decode(ParcelLetter.self, from: Data(contentsOf: place.appending(path: "parcel.json")))
      return (name, letter, try Data(contentsOf: place.appending(path: "content")))
    }
  }

  @Test func aSharedTextOrFileGoesOnceToTheChosenDeviceOrToAll() async {
    let left = Left()
    let one = await Self.model(SystemTakers(devices: [Self.phone, Self.mac], takesFiles: true), Self.file, left)
    #expect(one.canLeave && one.status == nil && one.title == .anyDevice)
    await one.leave(for: Self.mac)
    await one.leave(for: Self.phone)
    #expect(one.isFinished && one.done == .taker("mac-1"))
    let all = await Self.model(SystemTakers(devices: [Self.phone, Self.mac], takesFiles: true), Self.text, left)
    await all.leave(for: nil)
    #expect(left.to == [["mac-1"], nil] && left.signals == 2)
    #expect(left.parcels == [Self.file.parcels, Self.text.parcels])
  }

  @Test func theSheetSaysWhyNothingCanBeSent() async {
    let left = Left()
    let alone = await Self.model(SystemTakers(), Self.text, left)
    #expect(alone.status == .noTaker && !alone.canLeave)
    let off = await Self.model(SystemTakers(devices: [Self.mac], takesFiles: true), Self.text, left, isSynced: false)
    #expect(off.status == .noTaker && off.takers.isEmpty)
    let folder = SystemTakers(devices: [Self.mac], takesFiles: false)
    let file = await Self.model(folder, Self.file, left)
    #expect(file.status == .needsRelay && !file.canLeave)
    await file.leave(for: Self.mac)
    let text = await Self.model(folder, Self.text, left)
    #expect(text.canLeave && text.status == nil)
    let long = SharedItem(content: .parcels([.text(String(repeating: "a", count: SharedParcel.longestInlineText + 1))]))
    #expect(await Self.model(folder, long, left).status == .needsRelay)
    #expect(left.parcels.isEmpty)
  }

  @Test func aFailedHandOverSaysSoAndCanBeTriedAgain() async {
    let left = Left()
    left.failure = .tooLarge
    let model = await Self.model(SystemTakers(devices: [Self.mac], takesFiles: true), Self.file, left)
    await model.leave(for: Self.mac)
    #expect(model.saveNote == .tooLarge && !model.isFinished && left.signals == 0)
    left.failure = nil
    await model.leave(for: Self.mac)
    #expect(model.isFinished && left.signals == 1)
  }

  @Test func whatIsHandedOverIsWholeAndInOrder() throws {
    let scratch = try ScratchDirectory()
    let clock = Mutex<Int64>(1_000)
    let handover = ParcelHandover(directory: scratch.url, nowMs: { clock.withLock { $0 += 1; return $0 } })
    let file = scratch.url.appending(path: "some file.bin")
    try Data([0, 1, 2, 255]).write(to: file)
    try handover.leave(text: "two\nlines é", for: ["mac-1"])
    try handover.leave(file: file, name: "some file.bin", for: nil)
    let letters = try Self.letters(in: scratch.url)
    #expect(letters.map(\.letter) == [
      ParcelLetter(isText: true, name: "", to: ["mac-1"], createdMs: 1_001), ParcelLetter(isText: false, name: "some file.bin", to: nil, createdMs: 1_002),
    ])
    #expect(letters.map(\.content) == [Data("two\nlines é".utf8), Data([0, 1, 2, 255])])
    #expect(letters.allSatisfy { !$0.name.hasPrefix(".") })
    #expect(FileManager.default.fileExists(atPath: file.path(percentEncoded: false)))
  }

  @Test func whatCanNotBeSentLeavesNothingBehind() throws {
    let scratch = try ScratchDirectory()
    let handover = ParcelHandover(directory: scratch.url)
    let (large, link, target) = (scratch.url.appending(path: "large"), scratch.url.appending(path: "link"), scratch.url.appending(path: "target"))
    try Data([1]).write(to: target)
    try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
    FileManager.default.createFile(atPath: large.path(percentEncoded: false), contents: nil)
    let handle = try FileHandle(forWritingTo: large)
    try handle.truncate(atOffset: UInt64(SharedParcel.mostBytes) + 1)
    #expect(throws: ParcelFailure.tooLarge) { try handover.leave(file: large, name: "large", for: nil) }
    try handle.truncate(atOffset: UInt64(SharedParcel.mostBytes))
    try handle.close()
    #expect(throws: ParcelFailure.notAFile) { try handover.leave(file: link, name: "link", for: nil) }
    #expect(throws: ParcelFailure.notAFile) { try handover.leave(file: scratch.url, name: "folder", for: nil) }
    #expect(throws: ParcelFailure.unreadable) { try handover.leave(file: scratch.url.appending(path: "gone"), name: "gone", for: nil) }
    #expect(throws: ParcelFailure.couldNotSave) { try ParcelHandover(directory: nil).leave(text: "a", for: nil) }
    let parcels = scratch.url.appending(path: "Parcels").path(percentEncoded: false)
    #expect(try FileManager.default.contentsOfDirectory(atPath: parcels).isEmpty)
    try handover.leave(file: large, name: "large", for: nil)
    #expect(try FileManager.default.contentsOfDirectory(atPath: parcels).count == 1)
  }

  @Test func aSharedPictureIsAFileAndAPageIsNot() async throws {
    let scratch = try ScratchDirectory()
    let picture = scratch.url.appending(path: "sunset.png")
    try Data("not really".utf8).write(to: picture)
    let image = try #require(NSItemProvider(contentsOf: picture))
    image.suggestedName = "sunset.png"
    let page = NSItemProvider(object: try #require(URL(string: "https://a.example/")) as NSURL)
    let words = NSItemProvider(object: "just words" as NSString)
    #expect(ParcelLoader.fileType(of: image)?.conforms(to: .image) == true)
    #expect(ParcelLoader.fileType(of: page) == nil && ParcelLoader.fileType(of: words) == nil)
    let request = ShareInputLoader.Request(providers: [image], contextTitle: "")
    let item = await ShareInputLoader.read(request, source: .shareExtension, gate: SwiftLinkGate())
    #expect(item.parcels.count == 1 && item.parcels.first?.label.hasPrefix("sunset") == true)
    try await ParcelLoader.leave(item.parcels, from: request, for: ["mac-1"], at: ParcelHandover(directory: scratch.url))
    let letters = try Self.letters(in: scratch.url)
    #expect(letters.map(\.letter.name) == ["sunset.png"] && letters.map(\.content) == [Data("not really".utf8)])
  }

  @Test func severalSharedThingsAreHandedOverTogetherOrNotAtAll() async throws {
    let scratch = try ScratchDirectory()
    let clock = Mutex<Int64>(1_000)
    let handover = ParcelHandover(directory: scratch.url, nowMs: { clock.withLock { $0 += 1; return $0 } })
    let names = ["one.png", "two.png", "three.png"]
    for name in names { try Data(name.utf8).write(to: scratch.url.appending(path: name)) }
    let providers = try names.map { try #require(NSItemProvider(contentsOf: scratch.url.appending(path: $0))) }
    let folder = scratch.url.appending(path: "Parcels").path(percentEncoded: false)
    let left: @Sendable () throws -> [String] = { try FileManager.default.contentsOfDirectory(atPath: folder) }
    let early = Mutex<[String]>([])
    let gone = NSItemProvider()
    gone.registerFileRepresentation(forTypeIdentifier: UTType.png.identifier, visibility: .all) { answer in
      early.withLock { $0 += ((try? left()) ?? ["nothing"]).filter { !$0.hasPrefix(".") } }
      answer(nil, false, CocoaError(.fileReadNoSuchFile))
      return nil
    }
    let parcels = [.text("words")] + names.indices.map { SharedParcel.file(name: names[$0], provider: $0) }
    for failing in names.indices {
      var some = providers
      some[failing] = gone
      await #expect(throws: ParcelFailure.unreadable) {
        try await ParcelLoader.leave(parcels, from: ShareInputLoader.Request(providers: some, contextTitle: ""), for: nil, at: handover)
      }
      #expect(try left().isEmpty, "\(names[failing]) failed")
    }

    #expect(early.withLock { $0 } == [], "nothing shows while others are still copied")

    let made = try [handover.make(text: "a", for: nil), handover.make(text: "b", for: nil), handover.make(text: "c", for: nil)]
    #expect(try left().count == 3 && left().allSatisfy { $0.hasPrefix(".") })
    try FileManager.default.removeItem(at: made[1].hidden)
    #expect(throws: ParcelFailure.couldNotSave) { try handover.show(made) }
    #expect(try left().isEmpty, "what already showed is taken back")

    try await ParcelLoader.leave(parcels, from: ShareInputLoader.Request(providers: providers, contextTitle: ""), for: nil, at: handover)
    #expect(try Self.letters(in: scratch.url).map(\.content) == (["words"] + names).map { Data($0.utf8) }, "a second try sends each of them once")
  }

  @Test func anOlderSnapshotHasNoTakersAndANewOneKeepsThem() throws {
    let old = SnapshotStore.decode(Data(#"{"version":1,"isSyncEnabled":true}"#.utf8))
    #expect(old.isSyncEnabled && old.takers == SystemTakers())
    let new = SystemSnapshot(isSyncEnabled: true, takers: SystemTakers(devices: [Self.phone], takesFiles: true))
    #expect(SnapshotStore.decode(try JSONEncoder().encode(new)).takers == new.takers)
  }

  @Test func noticesNameTheDeviceAndNeverCarryTheWholeText() throws {
    let long = String(repeating: "word ", count: 500)
    let text = ParcelNotice.text(key: "drop:abc-1", from: "MacBook\u{202E} Pro\n", text: long)
    #expect(text.title == "Text from MacBook Pro" && text.detail.count <= 200)
    let draft = try #require(text.draft)
    #expect(draft.category == .text && draft.info == [SystemNotices.parcelKey: "drop:abc-1"])
    #expect(ParcelNotice.text(key: "drop:../x", from: nil, text: "a").draft == nil)
    #expect(ParcelNotice.file(from: nil, name: "a.pdf").title == "File from another device")
    #expect(ParcelNotice.file(from: "Mac", name: "a.pdf").draft?.category == .parcel)
    #expect(ParcelNotice.sent(name: "a.pdf", to: ["Mac", "iPad"]).draft == nil)
    #expect(ParcelNotice.notSent(name: "a.pdf", why: "why").draft?.info == [SystemNotices.problemKey: "1"])
    let unsent = ["a.pdf", "", nil].map { ParcelNotice.notSent(name: $0, why: "why").title }
    #expect(unsent == ["Didn’t Send “a.pdf”", "Didn’t Send What You Shared", "Didn’t Send Your Text"])
  }

  @Test func onlyOurOwnTapsAreAnswered() {
    func parse(_ category: String, _ info: [String: String], _ action: String = UNNotificationDefaultActionIdentifier) -> NotificationResponse? {
      NotificationResponse.parse(action: action, category: category, info: info)
    }
    let key = [SystemNotices.parcelKey: "drop:abc-1"]
    #expect(parse("ardia.text", key) == .showText("drop:abc-1"))
    #expect(parse("ardia.text", key, SystemNotices.copyAction) == .copyText("drop:abc-1"))
    #expect(parse("ardia.text", key, "delete") == nil)
    for forged in ["", "abc", "drop:", "drop:a/b", "sched:abc", "drop:" + String(repeating: "a", count: 500)] {
      #expect(parse("ardia.text", [SystemNotices.parcelKey: forged]) == nil)
    }
    #expect(parse("ardia.parcel", [:]) == .showDownloads)
    #expect(parse("ardia.parcel", [SystemNotices.problemKey: "1"]) == nil)
  }
}
