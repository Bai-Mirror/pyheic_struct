import Foundation
@testable import StillMovesEngine

/// 假相册：内容全在内存里，能在任何一步出错、卡住（等于被杀）、不回应。
final class FakeLibrary: PhotoLibrary, DeletionGateway, @unchecked Sendable {
    struct Asset { var name: String; var taken: Date?; var photo: Data; var movie: Data?; var cloud = false; var edited = false; var favorite = false; var place: Double?; var albums: Set<String> = []; var size = (4032, 3024) }
    enum Step: String { case list, copy, original, save, commit, saved, check, facts, existing, deleteAsked, dialogUp }

    private let lock = NSLock()
    private var _assets: [String: Asset] = [:]
    private var order: [String] = []
    private var next = 0
    private var changed: [(Int, String, Bool)] = []
    private var _accessNow = LibraryAccess.full
    private var _hook: (@Sendable (Step, String) async throws -> Void)?
    private var _deleteAnswer: @Sendable ([String]) async throws -> DeleteOutcome = { _ in .finished }
    private(set) var copies: [String: Int] = [:]
    private(set) var prompts: [[String]] = []
    /// “部分照片”时看得见哪些。`nil`：都看得见。程序自己新存的也看得见。
    private var _visible: Set<String>?
    var visible: Set<String>? { get { locked { _visible } } set { locked { _visible = newValue } } }
    private var seen: [String: Asset] { locked { guard _accessNow == .limited, let v = _visible else { return _assets }; return _assets.filter { v.contains($0.key) } } }
    /// 存进去时少了什么；`stubborn`：补也补不上。
    var forget: (@Sendable (inout Asset) -> Void)?
    var stubborn = false
    private(set) var fixed = 0
    var tokenError: LibraryError?
    var reportsSize = true
    /// 存进去时把声音弄丢，或者改动文件。
    var spoil: (@Sendable (Data, Data) -> (Data, Data?))?

    private func locked<T>(_ f: () throws -> T) rethrows -> T { lock.lock(); defer { lock.unlock() }; return try f() }
    var assets: [String: Asset] { get { locked { _assets } } set { locked { _assets = newValue } } }
    var accessNow: LibraryAccess { get { locked { _accessNow } } set { locked { _accessNow = newValue } } }
    var hook: (@Sendable (Step, String) async throws -> Void)? { get { locked { _hook } } set { locked { _hook = newValue } } }
    var deleteAnswer: @Sendable ([String]) async throws -> DeleteOutcome { get { locked { _deleteAnswer } } set { locked { _deleteAnswer = newValue } } }
    var live: [String] { locked { _assets.filter { $0.value.movie != nil }.map(\.key) } }

    @discardableResult func add(_ a: Asset) -> String {
        locked { next += 1; let id = "a\(next)"; _assets[id] = a; order.append(id); changed.append((changed.count + 1, id, false)); return id }
    }
    func drop(_ ids: [String]) { locked { for i in ids { _assets[i] = nil; order.removeAll { $0 == i }; changed.append((changed.count + 1, i, true)) } } }

    func access() -> LibraryAccess { accessNow }
    func countImages() async throws -> Int { seen.count }
    func changeToken() async throws -> Data { Data("\(locked { changed.count })".utf8) }
    private func info(_ id: String) -> AssetInfo? { seen[id].map { AssetInfo(id: id, filename: $0.name, taken: $0.taken, isLive: $0.movie != nil, pixels: $0.size.0 * $0.size.1) } }
    func listImages(from cursor: Data?, limit: Int) async throws -> AssetPage {
        try await hook?(.list, "")
        let start = cursor.flatMap { Int(String(decoding: $0, as: UTF8.self)) } ?? 0, all = { let s = seen; return locked { order }.filter { s[$0] != nil } }(), end = min(start + limit, all.count)
        return AssetPage(assets: all[min(start, end)..<end].compactMap(info), next: end < all.count ? Data("\(end)".utf8) : nil)
    }
    func images(ids: [String]) async throws -> [AssetInfo] { ids.compactMap(info) }
    func changes(since token: Data) async throws -> LibraryChanges {
        if let e = tokenError { tokenError = nil; throw e }
        let from = Int(String(decoding: token, as: UTF8.self)) ?? 0
        return locked { let c = changed.filter { $0.0 > from }; return LibraryChanges(touched: c.filter { !$0.2 }.map(\.1), deleted: c.filter(\.2).map(\.1), token: Data("\(changed.count)".utf8)) }
    }
    func sizeOfOriginal(_ id: String) async -> Int64? { reportsSize ? assets[id].map { Int64($0.photo.count) } : nil }
    func copyOriginal(_ id: String, to file: URL, network: Bool) async throws {
        try await hook?(.copy, id)
        guard let a = seen[id] else { throw LibraryError.missing }
        if a.cloud && !network { throw LibraryError.needsNetwork }
        if network { try await hook?(.original, id) }
        locked { copies[id, default: 0] += 1 }
        try a.photo.write(to: file)
    }
    func saveLivePhoto(still: URL, video: URL, name: String, like original: String, willCreate: @escaping @Sendable (String) throws -> Void) async throws {
        try await hook?(.save, original)
        guard let old = assets[original] else { throw LibraryError.missing }
        var photo = try Data(contentsOf: still), movie: Data? = try Data(contentsOf: video)
        if let spoil { (photo, movie) = spoil(photo, movie!) }
        let (p, m) = (photo, movie), id = locked { next += 1; return "a\(next)" }
        try willCreate(id)
        let make: @Sendable () -> Void = { [self] in locked {
            var new = Asset(name: name + "." + still.pathExtension, taken: old.taken, photo: p, movie: m, favorite: old.favorite, place: old.place, albums: old.albums, size: old.size)
            forget?(&new); _assets[id] = new; _visible?.insert(id)
            order.append(id); changed.append((changed.count + 1, id, false))
        } }
        // 进程死了，系统那边照样把它存完
        if lateCommit { _ = Task.detached { try await Task.sleep(for: .milliseconds(60)); make() } }
        try await hook?(.commit, original)
        if !lateCommit { make() }
        try await hook?(.saved, original)
    }
    var lateCommit = false
    func livePhotos(takenLike original: String) async throws -> [LiveCandidate] { let t = seen[original]?.taken; return seen.filter { $0.value.movie != nil && $0.value.taken == t }.map { LiveCandidate(id: $0.key, filename: $0.value.name) }.sorted { $0.id < $1.id } }
    func fill(_ what: Set<Detail>, of id: String, from original: String) async throws {
        locked {
            fixed += 1; guard !stubborn, let o = _assets[original] else { return }
            if what.contains(.time) { _assets[id]!.taken = o.taken }; if what.contains(.place) { _assets[id]!.place = o.place }
            if what.contains(.favorite) { _assets[id]!.favorite = true }; if what.contains(.album) { _assets[id]!.albums.formUnion(o.albums) }
        }
    }
    func lastCheck(_ pairs: [(original: String, new: String)]) -> [String: Withheld] {
        let s = seen; var out: [String: Withheld] = [:]
        for p in pairs {
            if let n = s[p.new] { if n.movie == nil || n.edited { out[p.original] = .newPhotoBad } else if let o = s[p.original] { if o.edited { out[p.original] = .editedSince } } else { out[p.original] = .hidden } } else { out[p.original] = .newPhotoGone }
        }
        return out
    }
    func copyLivePhoto(_ id: String, still: URL, video: URL, network: Bool) async throws {
        try await hook?(.check, id)
        guard let a = seen[id], let m = a.movie else { throw LibraryError.missing }
        if a.cloud && !network { throw LibraryError.needsNetwork }
        if a.cloud { try await hook?(.original, id) }
        try a.photo.write(to: still); try m.write(to: video)
    }
    func facts(_ id: String) async throws -> AssetFacts? {
        try await hook?(.facts, id)
        return seen[id].map { AssetFacts(isLive: $0.movie != nil, hasPairedVideo: $0.movie != nil, edited: $0.edited, width: $0.size.0, height: $0.size.1, taken: $0.taken, latitude: $0.place, longitude: $0.place, favorite: $0.favorite, albums: $0.albums) }
    }
    func existing(_ ids: [String]) async throws -> Set<String> {
        try await hook?(.existing, "")
        guard accessNow != .none else { throw LibraryError.denied }
        let s = seen; return Set(ids.filter { s[$0] != nil })
    }
    func requestDelete(_ ids: [String], lastLook: @escaping @Sendable ([String]) -> [String]) async throws -> DeleteOutcome {
        try await hook?(.deleteAsked, "")
        let go = lastLook(ids)
        guard !go.isEmpty else { return .finished }
        locked { prompts.append(go) }
        try await hook?(.dialogUp, "")
        return try await deleteAnswer(go)
    }
}

final class FakeDevice: DeviceStatus, @unchecked Sendable {
    private let lock = NSLock()
    private var _net = NetworkState(online: true, metered: false), _free: Int64 = 50 << 30
    var net: NetworkState { get { lock.withLock { _net } } set { lock.withLock { _net = newValue } } }
    var free: Int64 { get { lock.withLock { _free } } set { lock.withLock { _free = newValue } } }
    func network() -> NetworkState { net }
    func freeBytes() -> Int64 { free }
}

/// 永远不回来：对引擎来说就是进程在这里没了。
func never() async { await withUnsafeContinuation { (_: UnsafeContinuation<Void, Never>) in } }

/// 一套能“杀掉重开”的东西。
final class Rig: @unchecked Sendable {
    let library = FakeLibrary(), device = FakeDevice(), home: URL
    var ledger: Ledger, engine: Engine
    static let fixtures = Bundle.module.resourceURL!.appendingPathComponent("Fixtures")
    static func data(_ name: String) -> Data { try! Data(contentsOf: fixtures.appendingPathComponent(name)) }

    init() throws {
        home = FileManager.default.temporaryDirectory.appendingPathComponent("sm-\(UUID().uuidString)")
        ledger = try Ledger(file: home.appendingPathComponent("ledger.sqlite"))
        engine = Engine(library: library, device: device, ledger: ledger, work: home.appendingPathComponent("w0"), settle: .milliseconds(200))
    }
    deinit { try? FileManager.default.removeItem(at: home) }
    private var life = 0
    func reopen() throws {
        life += 1
        library.hook = nil
        ledger = try Ledger(file: home.appendingPathComponent("ledger.sqlite"))
        engine = Engine(library: library, device: device, ledger: ledger, work: home.appendingPathComponent("w\(life)"), settle: .milliseconds(200))
    }
    @discardableResult func add(_ fixture: String, name: String? = nil, cloud: Bool = false, edited: Bool = false, taken: Date? = Date(timeIntervalSince1970: 1_700_000_000)) -> String {
        library.add(.init(name: name ?? fixture, taken: taken, photo: Self.data(fixture), cloud: cloud, edited: edited))
    }
    /// 等到它停下来。
    @discardableResult func idle(_ seconds: Double = 20) async -> Snapshot {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if await !engine.isBusy { return await engine.snapshot() }
            try? await Task.sleep(for: .milliseconds(5))
        }
        return await engine.snapshot()
    }
    func scan() async -> Snapshot { await engine.wake(); return await idle() }
    func convertAll() async throws -> Snapshot { try await engine.convert(nil); return await idle() }
    func remover(timeout: Duration = .seconds(5)) -> OriginalRemover {
        OriginalRemover(library: library, gateway: library, ledger: ledger, work: home.appendingPathComponent("r"), timeout: timeout)
    }
}
