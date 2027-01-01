import ArdiaCoreKit
import ArdiaSettings
import Foundation
import Network
import Synchronization
import Testing
@testable import ArdiaRuntime

@Suite("Requests to a relay", .loadsPages, .timeLimit(.minutes(1)))
struct RelayConnectionTests {
  nonisolated static func request(_ url: String, body: Data? = nil, most: UInt64 = 1_000, waitMs: UInt32 = 5_000) -> RelayRequest {
    RelayRequest(method: body == nil ? .get : .put, url: url, token: "secret", device: "phone", body: body, mostBytes: most, waitMs: waitMs)
  }

  @concurrent
  nonisolated static func send(_ request: RelayRequest, over connection: RelayConnection) async -> Result<RelayReply, any Error> {
    Result { try connection.send(request: request) }
  }

  @Test("A request carries the token, the device and the body, and nothing else that names the person")
  func carriesTheRequest() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    relay.answer { _ in LoopbackRelay.Answer(status: 201, body: Data("yes".utf8), headers: ["set-cookie": "a=b"]) }
    let connection = RelayConnection()
    let url = "http://\(relay.address)/v1/file/a/b/c"
    for _ in 0..<2 {
      let reply = try await Self.send(Self.request(url, body: Data([1, 2, 3])), over: connection).get()
      #expect(reply == RelayReply(status: 201, body: Data("yes".utf8)))
    }
    #expect(relay.asked.count == 2)
    for asked in relay.asked {
      #expect(asked.method == "PUT" && asked.target == "/v1/file/a/b/c" && asked.body == Data([1, 2, 3]))
      #expect(asked.headers["authorization"] == "Bearer secret" && asked.headers["x-gaz-device"] == "phone")
      #expect(asked.headers["cookie"] == nil)
    }
  }

  @Test("A redirect is reported, never followed")
  func refusesRedirects() async throws {
    let (relay, elsewhere) = (try await LoopbackRelay(), try await LoopbackRelay())
    defer {
      relay.stop()
      elsewhere.stop()
    }
    let target = "http://\(elsewhere.address)/v1/stolen"
    relay.answer { _ in LoopbackRelay.Answer(status: 307, body: Data(), headers: ["location": target]) }
    let reply = try await Self.send(Self.request("http://\(relay.address)/v1/door"), over: RelayConnection()).get()
    #expect(reply.status == 307)
    #expect(elsewhere.asked.isEmpty)
  }

  @Test("An answer over the limit is cut off")
  func capsAnswers() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    relay.answer { _ in LoopbackRelay.Answer(status: 200, body: Data(count: 101)) }
    let url = "http://\(relay.address)/v1/changes/a"
    let connection = RelayConnection()
    #expect(try await Self.send(Self.request(url, most: 101), over: connection).get().body.count == 101)
    await #expect(throws: RelayWireError.TooLong) { try await Self.send(Self.request(url, most: 100), over: connection).get() }
  }

  @Test("Stopping ends a request that waits, and the next one works")
  func stops() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let held = DispatchSemaphore(value: 0)
    let asked = AsyncStream.makeStream(of: Void.self)
    relay.answer { _ in
      asked.continuation.yield()
      held.wait()
      return LoopbackRelay.Answer(status: 200, body: Data())
    }
    let connection = RelayConnection()
    let url = "http://\(relay.address)/v1/changes/a"
    let waiting = Task { await Self.send(Self.request(url, waitMs: 60_000), over: connection) }
    for await _ in asked.stream { break }
    connection.stop()
    await #expect(throws: RelayWireError.Stopped) { try await waiting.value.get() }
    held.signal()
    relay.answer { _ in LoopbackRelay.Answer(status: 200, body: Data()) }
    #expect(try await Self.send(Self.request(url), over: connection).get().status == 200)
  }

  @Test("Nothing that answers is unreachable, and only plain hosts are asked")
  func refusesOddPlaces() async throws {
    let connection = RelayConnection()
    for url in ["http://127.0.0.1:1/v1/door", "http://relay.example/v1/door", "ftp://relay.example/", "https://user@relay.example/", "https:///v1", ""] {
      await #expect(throws: RelayWireError.Unreachable) { try await Self.send(Self.request(url, waitMs: 1_000), over: connection).get() }
    }
    #expect(RelayConnection.isAllowed(try #require(URL(string: "https://gaz-relay.someone.workers.dev/v1/door"))))
  }

  @Test("The live connection hears of each change, and comes back when it drops")
  func hearsChanges() async throws {
    let relay = try await LiveLoopback()
    defer { relay.stop() }
    let heard = AsyncStream.makeStream(of: UInt64.self)
    let live = RelayLive()
    live.follow(Self.request("http://\(relay.address)/v1/live/a"), over: RelayConnection()) { heard.continuation.yield($0) }
    var changes = heard.stream.makeAsyncIterator()
    #expect(await changes.next() == 1)
    #expect(await changes.next() == 2)
    live.stop()
    #expect(RelayLive.opening(Self.request("https://relay.example/v1/live/a"))?.url?.absoluteString == "wss://relay.example/v1/live/a")
    #expect(RelayLive.opening(Self.request("https://relay.example/v1/live/a"))?.value(forHTTPHeaderField: "authorization") == "Bearer secret")
    #expect(RelayLive.opening(Self.request("http://relay.example/v1/live/a")) == nil)
  }

  @Test("The live connection waits longer after each failure and starts over once it worked")
  func pauses() {
    var pause = RelayPause()
    let waits = (0..<10).map { _ in pause.take(jitter: 0) }
    #expect(waits == [1, 2, 4, 8, 16, 32, 64, 128, 256, 300].map { .seconds($0) })
    #expect(pause.take(jitter: 5) == .seconds(301))
    pause.reset()
    #expect(pause.take(jitter: 0.5) == .milliseconds(1_500))
  }

  @Test("Only a short message with a position says that something changed")
  func readsNews() {
    #expect(RelayNews.read(.string("pong")) == .pong)
    #expect(RelayNews.read(.string(#"{"seq":7}"#)) == .changed(7))
    #expect(RelayNews.read(.data(Data(#"{"seq":8}"#.utf8))) == .changed(8))
    #expect(RelayNews.read(.string(#"{"seq":7,"mail":"a"}"#)) == .mail)
    for odd in ["", "7", #"{"seq":-1}"#, #"{"seq":"7"}"#, #"{"seq":7,"more":""# + String(repeating: "x", count: 4_096) + #""}"#] {
      #expect(RelayNews.read(.string(odd)) == nil)
    }
  }

  @Test("A relay's problems say what to do, and only the ones that need the person ask to connect again")
  func showsProblems() {
    #expect(LiveSettings.attention(.offline, onRelay: true, relay: .unreachable) == .stalled)
    #expect(LiveSettings.attention(.offline, onRelay: true, relay: .dayLimit) == .stalled)
    #expect(LiveSettings.attention(.offline, onRelay: true, relay: .denied) == .relay)
    #expect(LiveSettings.attention(.offline, onRelay: true, relay: .gone) == .relay)
    #expect(LiveSettings.attention(.chainMissing, onRelay: true) == .relay)
    #expect(LiveSettings.attention(.chainMissing) == .folder)
    #expect(LiveSettings.attention(.offline) == .stalled)
    #expect(LiveSettings.status(.offline, pending: 0) == "Waiting for iCloud Drive")
    #expect(LiveSettings.status(.offline, pending: 0, onRelay: true, relay: .unreachable) == "Gaz can’t reach your relay. Check your internet connection.")
    #expect(LiveSettings.status(.chainMissing, pending: 0, onRelay: true) == "Your computer hasn’t synced to this relay yet.")
  }
}

nonisolated final class LiveLoopback: Sendable {
  private let listener: NWListener
  private let queue = DispatchQueue(label: "live-loopback")
  private let connections = Mutex<[NWConnection]>([])

  init() async throws {
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
    parameters.defaultProtocolStack.applicationProtocols.insert(NWProtocolWebSocket.Options(), at: 0)
    listener = try NWListener(using: parameters)
    listener.newConnectionHandler = { [weak self] in self?.accept($0) }
    let states = AsyncStream<NWListener.State> { continuation in
      listener.stateUpdateHandler = { continuation.yield($0) }
    }
    listener.start(queue: queue)
    for await state in states {
      if case .ready = state { return }
      if case .failed(let error) = state { throw error }
    }
  }

  var address: String { "127.0.0.1:\(listener.port?.rawValue ?? 0)" }

  func stop() {
    listener.cancel()
    for connection in connections.withLock({ $0 }) { connection.cancel() }
  }

  private func accept(_ connection: NWConnection) {
    let count = connections.withLock { connections in
      connections.append(connection)
      return connections.count
    }
    let context = NWConnection.ContentContext(identifier: "news", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
    connection.stateUpdateHandler = { state in
      guard case .ready = state else { return }
      connection.send(
        content: Data(#"{"seq":\#(count)}"#.utf8), contentContext: context,
        completion: .contentProcessed { _ in if count == 1 { connection.cancel() } })
    }
    connection.start(queue: queue)
  }
}
