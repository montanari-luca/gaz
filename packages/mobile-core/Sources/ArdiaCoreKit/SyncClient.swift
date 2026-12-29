public import ArdiaMobile
public import Foundation

public final class SyncClient: Sendable {
    public let session: SyncSession

    public init(session: SyncSession) {
        self.session = session
    }

    public var deviceId: String {
        session.deviceId()
    }

    public func cycle(
        _ local: LocalBrowsing,
        retiring: Bool = false,
        deadline: Duration? = nil
    ) async throws(CoreError) -> SyncCycle {
        let session = session
        let deadlineMs = deadline.map { UInt32(clamping: $0.components.seconds * 1000 + $0.components.attoseconds / 1_000_000_000_000_000) }
        do {
            return try await withTaskCancellationHandler {
                try await session.cycle(local: local, retiring: retiring, deadlineMs: deadlineMs)
            } onCancel: {
                session.cancel()
            }
        } catch {
            throw CoreError(folding: error)
        }
    }

    public func cachedSnapshot() async throws(CoreError) -> CachedSyncView {
        try await coreCall { try await session.cachedSnapshot() }
    }

    public func send(url: String, title: String, to device: String, profile: String, key: String) async throws(CoreError) {
        try await coreCall { try await session.send(url: url, title: title, toDevice: device, profileSyncId: profile, key: key) }
    }

    public func sendState(key: String, profileSyncId: String? = nil) async throws(CoreError) -> SendState {
        try await coreCall { try await session.sendState(key: key, profileSyncId: profileSyncId) }
    }

    public func acknowledge(_ tabs: [ReceivedTab]) async throws(CoreError) {
        try await coreCall { try await session.acknowledge(tabs: tabs) }
    }

    public func acknowledgeRemovals(_ removals: [HistoryRemoval]) async throws(CoreError) {
        try await coreCall { try await session.acknowledgeRemovals(removals: removals) }
    }

    public func schedule(_ page: PageToSchedule) async throws(CoreError) {
        try await coreCall { try await session.schedule(page: page) }
    }

    public func cancelSchedule(key: String, profile: String) async throws(CoreError) {
        try await coreCall { try await session.cancelSchedule(key: key, profileSyncId: profile) }
    }

    public func scheduled(at time: LocalTime) async throws(CoreError) -> [ScheduledPage] {
        try await coreCall { try await session.scheduled(at: time) }
    }

    public func answerSchedules(_ pages: [AnsweredPage], at time: LocalTime) async throws(CoreError) {
        try await coreCall { try await session.answerSchedules(pages: pages, at: time) }
    }

    public func commandsToDo() async throws(CoreError) -> [AskedHere] {
        try await coreCall { try await session.commandsToDo() }
    }

    public func closeTabThere(url: String, on device: String, profile: String) async throws(CoreError) {
        try await coreCall { _ = try await session.closeTabThere(url: url, deviceId: device, profileSyncId: profile) }
    }

    public func bringTabs(from device: String, profile: String) async throws(CoreError) -> TabsBrought {
        try await coreCall { try await session.bringTabs(deviceId: device, profileSyncId: profile) }
    }

    public func parcels() async throws(CoreError) -> [ProfileParcelViews] {
        try await coreCall { try await session.parcels() }
    }

    public func send(_ parcel: ParcelToSend) async throws(CoreError) -> DropProblem? {
        try await coreCall { try await session.sendParcel(parcel: parcel) }
    }

    @discardableResult
    public func forgetParcel(_ id: String?, profile: String) async throws(CoreError) -> Bool {
        try await coreCall { try await session.forgetParcel(profileSyncId: profile, id: id) }
    }

    public func collectSharedParcels() async throws(CoreError) -> SharedParcels {
        try await coreCall { try await session.collectSharedParcels() }
    }

    public func carryParcelsOut() async throws(CoreError) -> [CarryNotice] {
        try await coreCall { try await session.carryParcelsOut() }
    }

    public func carryParcelsIn() async throws(CoreError) -> [CarryNotice] {
        try await coreCall { try await session.carryParcelsIn() }
    }

    public func pauseParcels() {
        session.pauseParcels()
    }

    public func resumeParcels() {
        session.resumeParcels()
    }

    public func tryParcelsAgainNow() {
        session.tryParcelsAgainNow()
    }

    public func hasParcelsToSend() async throws(CoreError) -> Bool {
        try await coreCall { try await session.hasParcelsToSend() }
    }

    public func addBookmark(url: String, title: String, profile: String) async throws(CoreError) -> Bool {
        try await coreCall { try await session.addBookmark(url: url, title: title, profileSyncId: profile) }
    }

    public func removeBookmark(key: String, profile: String) async throws(CoreError) {
        try await coreCall { try await session.removeBookmark(key: key, profileSyncId: profile) }
    }

    public func stop(_ local: LocalBrowsing) async throws(CoreError) -> Bool {
        try await coreCall { try await session.stop(local: local) }
    }

    public func forget() async throws(CoreError) {
        try await coreCall { try await session.forget() }
    }

    public func retire() async throws(CoreError) {
        try await coreCall { try await session.retire() }
    }

    public func changeToRelay(_ relay: SyncRelay, identity: String) async throws(CoreError) {
        try await coreCall { try await session.changeToRelay(relay: relay, folderIdentity: identity) }
    }

    public func movedTo(over wire: any RelayWire) async throws(CoreError) -> SyncRelay? {
        try await coreCall { try await session.movedTo(wire: wire) }
    }
}

public struct StartedSync: Sendable {
    public let client: SyncClient
    public let cached: CachedSyncView
}

extension CoreClient {
    public func startSync(_ start: SyncStart, folder: any SyncFolder, store: any LocalStore) async throws(CoreError) -> StartedSync {
        let core = core
        let started = try await coreCall { try await core.startSync(start: start, folder: folder, store: store) }
        return StartedSync(client: SyncClient(session: started.session), cached: started.cached)
    }

    public func startSync(_ start: SyncStart, relay: SyncRelay, store: any LocalStore) async throws(CoreError) -> StartedSync {
        let core = core
        let started = try await coreCall { try await core.startRelaySync(start: start, relay: relay, store: store) }
        return StartedSync(client: SyncClient(session: started.session), cached: started.cached)
    }

    public func relay(at address: String, secret: Data, over wire: any RelayWire) throws(CoreError) -> SyncRelay {
        do {
            return try core.relay(address: address, secret: secret, wire: wire)
        } catch {
            throw CoreError(folding: error)
        }
    }

    public func join(byInvite code: String, over wire: any RelayWire) -> RelayJoin? {
        core.joinByInvite(code: code, wire: wire)
    }

    public func askToJoin(at address: String, deviceName: String, over wire: any RelayWire) throws(CoreError) -> RelayJoin {
        do {
            return try core.askToJoin(address: address, deviceName: deviceName, wire: wire)
        } catch {
            throw CoreError(folding: error)
        }
    }
}
