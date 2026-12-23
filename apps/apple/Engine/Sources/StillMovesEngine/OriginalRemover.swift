import Foundation

/// 删一批的结果。
public struct RemovalReport: Sendable, Equatable {
    public enum Outcome: String, Sendable, Codable {
        /// 点了允许。`deleted` 是真的不在了的。
        case finished
        /// 点了“不允许”：什么都没变，不会自动再弹。
        case denied
        /// 系统的确认框没回应。那一次还在等，不发第二次。
        case waiting
        /// 系统报错。
        case failed
        /// 没有能删的。
        case nothing
    }
    public var outcome: Outcome
    public var deleted: [String]
    /// 这次没交给系统删的，和为什么。
    public var withheld: [String: Withheld]
    /// 真正交给系统、写进确认框的张数。核对期间改成“留着”的不在里面。
    public var asked: Int
    public init(outcome: Outcome, deleted: [String] = [], withheld: [String: Withheld] = [:], asked: Int = 0) { self.outcome = outcome; self.deleted = deleted; self.withheld = withheld; self.asked = asked }
}
public enum Withheld: String, Sendable, Codable {
    /// 新照片不在了，或者坏了。
    case newPhotoGone, newPhotoBad
    /// 新照片在 iCloud，现在取不下来，没法核对。
    case newPhotoUnreachable
    /// 转好以后，原片又在相册里改过。
    case editedSince
    /// 现在只能看到部分照片，看不到这张。
    case hidden
}

/// 删原片。只有用户点“删掉”才会走到这里；程序自己从不删，也没有别的入口。
///
/// 规矩：一次交给系统，只弹一个框；被拒绝就记下、不自动再弹；
/// 没回应时那次调用其实还在等，回来以前不发第二次，回来以后按结果补记；删没删成一律以相册里还在不在为准。
/// 这里多两步：交给系统之前，逐张重新核对新照片还在、还会动、内容没坏；
/// 核对要花时间，所以系统来取名单的那一刻再看一眼相册、再读一次账本：
/// 这期间新照片没了、哪张被改过、或者点了“留着”的，都不在名单里。
public actor OriginalRemover {
    let library: any PhotoLibrary
    let gateway: any DeletionGateway
    let ledger: Ledger
    let work: URL
    let timeout: Duration
    let giveUp: TimeInterval
    let now: @Sendable () -> Date
    let mayUseNetwork: @Sendable () async -> Bool

    private var busy = false
    private var inflight: Int?
    private var inflightSince = Date.distantPast
    private var late: [Int: [String]] = [:]
    private var number = 0

    public init(library: any PhotoLibrary, gateway: any DeletionGateway, ledger: Ledger, work: URL, timeout: Duration = .seconds(90), giveUp: TimeInterval = 600,
                now: @escaping @Sendable () -> Date = { Date() }, mayUseNetwork: @escaping @Sendable () async -> Bool = { false }) {
        self.library = library; self.gateway = gateway; self.ledger = ledger; self.work = work
        self.timeout = timeout; self.giveUp = giveUp; self.now = now; self.mayUseNetwork = mayUseNetwork
    }

    public var waitingForSystem: Bool { inflight != nil && now().timeIntervalSince(inflightSince) < giveUp }

    /// 删这些原片。只认账本里“等着决定”的；别的编号一律不理。
    /// `progress`：正在核对第几张。`settled`：超时过的那次终于有了结果。
    public func remove(_ ids: [String], progress: @escaping @Sendable (Int, Int) -> Void = { _, _ in }, settled: @escaping @Sendable (RemovalReport) -> Void = { _ in }) async -> RemovalReport {
        guard !busy else { return RemovalReport(outcome: .waiting) }
        busy = true; defer { busy = false }
        guard !waitingForSystem else { return RemovalReport(outcome: .waiting) }
        inflight = nil

        let wanted = Set(ids)
        guard let rows = try? ledger.tray().filter({ wanted.contains($0.id) }), !rows.isEmpty else { return RemovalReport(outcome: .nothing) }
        guard let here = try? await library.existing(rows.map(\.id)), library.access() == .full || library.access() == .limited else { return RemovalReport(outcome: .failed) }

        var go: [String] = [], withheld: [String: Withheld] = [:]
        let network = await mayUseNetwork()
        for (n, row) in rows.enumerated() {
            progress(n + 1, rows.count)
            // 看得见相册却没有这张：已经在别处删掉了
            guard here.contains(row.id) else { if library.access() != .full { withheld[row.id] = .hidden }; continue }
            switch await NewPhotoCheck.run(row, library: library, work: work, network: network) {
            case .good:
                if let f = try? await library.facts(row.id), !f.edited { go.append(row.id) } else { withheld[row.id] = .editedSince }
            case .unreachable: withheld[row.id] = .newPhotoUnreachable
            case .bad:
                let there = (try? await library.existing([row.newID ?? ""]))?.isEmpty == false
                withheld[row.id] = there ? .newPhotoBad : .newPhotoGone
            }
        }
        // 再拦一道：程序自己存进去的新照片，永远不会出现在要删的名单里
        guard let ours = try? ledger.madeByUs(go), ours.isEmpty else { return RemovalReport(outcome: .failed, withheld: withheld) }
        guard !go.isEmpty else { return RemovalReport(outcome: .nothing, withheld: withheld) }

        number += 1
        let id = number, keys = go, gateway = gateway, ledger = ledger, library = library, final = Final()
        let pairs = rows.filter { go.contains($0.id) }.map { (original: $0.id, new: $0.newID ?? "") }
        let was = Dictionary(uniqueKeysWithValues: rows.map { ($0.id, $0.tray) })
        inflight = id; inflightSince = now()
        // 优先级不能省：低优先级的线程上，系统相册走另一条后台通道，在模拟器里会一直等不到回应
        let call = Task.detached(priority: .userInitiated) {
            try await gateway.requestDelete(keys) { offered in
                let bad = library.lastCheck(pairs), offered = Set(offered)
                let go = (try? ledger.handOver(was.filter { offered.contains($0.key) && keys.contains($0.key) && bad[$0.key] == nil })) ?? []
                final.set(go, bad)
                return go
            }
        }
        let answered = await withTaskGroup(of: Bool.self) { g in
            g.addTask { _ = await Self.first(call); return true }
            g.addTask { [timeout] in try? await Task.sleep(for: timeout); return false }
            let r = await g.next() ?? false
            g.cancelAll()
            return r
        }
        guard answered else {
            late[id] = keys
            ledger.log("system has not answered, \(final.ids.count) handed over")
            Task(priority: .userInitiated) { [weak self] in
                let r = await call.result
                if let report = await self?.returned(id, r, final.ids) { settled(report) }
            }
            withheld.merge(final.bad) { a, _ in a }
            return RemovalReport(outcome: .waiting, deleted: await recordGone(keys), withheld: withheld, asked: final.ids.count)
        }
        inflight = nil
        let result = await call.result, asked = final.ids
        withheld.merge(final.bad) { a, _ in a }
        ledger.log("asked system to delete \(asked.count) of \(keys.count)")
        defer { ledger.takeBack(asked) }
        guard !asked.isEmpty || (try? result.get()) == nil else { return RemovalReport(outcome: .nothing, withheld: withheld) }
        switch result {
        case .success(.denied):
            ledger.log("denied")
            return RemovalReport(outcome: .denied, withheld: withheld, asked: asked.count)
        case .success(.finished):
            return RemovalReport(outcome: .finished, deleted: await recordGone(asked), withheld: withheld, asked: asked.count)
        case .failure(let e):
            ledger.log("delete failed: \(e)")
            return RemovalReport(outcome: .failed, deleted: await recordGone(asked), withheld: withheld, asked: asked.count)
        }
    }

    /// 交给系统的那一刻定下来的名单。
    private final class Final: @unchecked Sendable {
        private let lock = NSLock(); private var list: [String] = [], out: [String: Withheld] = [:]
        func set(_ l: [String], _ bad: [String: Withheld]) { lock.withLock { list = l; out = bad } }
        /// 最后一眼拿掉的。
        var bad: [String: Withheld] { lock.withLock { out } }
        var ids: [String] { lock.withLock { list } }
    }

    /// 等结果，但自己被取消时马上回来（不取消那次系统调用）。
    private static func first(_ call: Task<DeleteOutcome, Error>) async -> Bool {
        let (stream, c) = AsyncStream.makeStream(of: Void.self)
        Task { _ = await call.result; c.yield(); c.finish() }
        for await _ in stream { return true }
        return false
    }

    private func returned(_ id: Int, _ r: Result<DeleteOutcome, Error>, _ asked: [String]) async -> RemovalReport? {
        defer { ledger.takeBack(asked) }
        if inflight == id { inflight = nil }
        guard let keys = late.removeValue(forKey: id) else { return nil }
        ledger.log("late answer: \(r)")
        let gone = await recordGone(keys)
        switch r {
        case .success(.finished): return RemovalReport(outcome: .finished, deleted: gone, asked: asked.count)
        case .success(.denied): return RemovalReport(outcome: .denied, deleted: gone, asked: asked.count)
        case .failure: return RemovalReport(outcome: .failed, deleted: gone, asked: asked.count)
        }
    }

    /// 以相册为准：这些里面真的不在了的，记成删掉。
    private func recordGone(_ keys: [String]) async -> [String] {
        guard let still = try? await library.existing(keys), library.access() == .full || library.access() == .limited else { return [] }
        let gone = keys.filter { !still.contains($0) }
        try? ledger.recordDeleted(gone)
        return gone
    }
}
