import Foundation
import SQLite3

public enum ScanState: Int, Sendable { case waiting = 0, cloud, ordinary, found, unreadable, gone
    /// 名字不像三星拍的，没查。
    case outside
    /// 别的牌子的动态照片，这一版不转。
    case otherBrand
}
/// `saving`：新照片的编号已经记下、正要（或已经）交给系统，还没核对。
public enum ConvertState: Int, Sendable { case none = 0, queued, saving, done, failed }
/// `mustKeep`：转换装不下原片的某些内容，不给删。`lost`：新照片不在了，不给删。
public enum TrayState: Int, Sendable { case none = 0, undecided, marked, kept, deleted, mustKeep, lost }

public enum FailReason: String, Sendable, Codable {
    case icloud, wifi, unreadable, damaged, unsupported, refused, space, verify, missing
    /// 只能看到部分照片：上次存没存进去、原片在不在，都没法确认。
    case hidden
    /// 新照片已经在相册里，只是没能取回来核对。再试时先核对它。
    case recheck
}

/// 账本里的一行：一张名字像三星拍的照片。
public struct Item: Sendable, Equatable, Identifiable {
    public var id: String
    public var name: String
    public var taken: Date?
    public var pixels: Int
    public var bytes: Int64
    public var scan: ScanState
    public var convert: ConvertState
    public var fail: FailReason?
    public var newID: String?
    public var newBytes: Int64
    public var contentID: String?
    public var stillHash: String?
    public var videoHash: String?
    public var soundTracks: Int
    public var mustKeep: Bool
    public var notes: [Core.Note]
    public var tray: TrayState
    public var savingSince: Date?
    public init(id: String, name: String, taken: Date? = nil, pixels: Int, bytes: Int64, scan: ScanState, convert: ConvertState, fail: FailReason? = nil, newID: String? = nil, newBytes: Int64, contentID: String? = nil, stillHash: String? = nil, videoHash: String? = nil, soundTracks: Int, mustKeep: Bool, notes: [Core.Note], tray: TrayState, savingSince: Date? = nil) {
        self.id = id; self.name = name; self.taken = taken; self.pixels = pixels; self.bytes = bytes; self.scan = scan; self.convert = convert; self.fail = fail; self.newID = newID; self.newBytes = newBytes; self.contentID = contentID; self.stillHash = stillHash; self.videoHash = videoHash; self.soundTracks = soundTracks; self.mustKeep = mustKeep; self.notes = notes; self.tray = tray; self.savingSince = savingSince
    }
}

/// 存进系统之前就记下的事，重新打开后靠它判断存没存成。
public struct SavePlan: Sendable {
    public var newID: String
    public var contentID: String
    public var stillHash: String
    public var videoHash: String
    public var newBytes: Int64
    public var soundTracks: Int
    public var mustKeep: Bool
    public var notes: [Core.Note]
}

public struct LedgerError: Error, Sendable { public var message: String }

/// 账本：SQLite，一步一记。进程随时被杀都不坏；转换和删除的那几步写完会等到落盘，断电也不丢。
public final class Ledger: @unchecked Sendable {
    private let lock = NSLock()
    private var db: OpaquePointer?

    public init(file: URL) throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard sqlite3_open_v2(file.path, &db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, nil) == SQLITE_OK else {
            let m = db.map { String(cString: sqlite3_errmsg($0)) } ?? "open"
            sqlite3_close_v2(db)
            throw LedgerError(message: m)
        }
        sqlite3_busy_timeout(db, 3000)
        // 照片编号只在这台手机上有效，换手机恢复备份时别带过去
        var folder = file.deletingLastPathComponent(), values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        try exec("PRAGMA journal_mode=WAL"); try exec("PRAGMA synchronous=NORMAL"); try exec("PRAGMA fullfsync=1")
        try exec("""
        CREATE TABLE IF NOT EXISTS photo(
          id TEXT PRIMARY KEY, name TEXT NOT NULL, taken REAL, pixels INTEGER NOT NULL DEFAULT 0, bytes INTEGER NOT NULL DEFAULT 0,
          scan INTEGER NOT NULL DEFAULT 0, skip INTEGER NOT NULL DEFAULT 0,
          conv INTEGER NOT NULL DEFAULT 0, run INTEGER NOT NULL DEFAULT 0, fail TEXT,
          new_id TEXT, new_bytes INTEGER NOT NULL DEFAULT 0, content_id TEXT, still_hash TEXT, video_hash TEXT, sound INTEGER NOT NULL DEFAULT 0,
          must_keep INTEGER NOT NULL DEFAULT 0, notes TEXT, saving_since REAL,
          tray INTEGER NOT NULL DEFAULT 0, tray_at REAL)
        """)
        if try read("SELECT 1 FROM pragma_table_info('photo') WHERE name='wide'", [], { _ in true }).isEmpty { try exec("ALTER TABLE photo ADD COLUMN wide INTEGER NOT NULL DEFAULT 0") }
        try exec("CREATE INDEX IF NOT EXISTS by_scan ON photo(scan, conv)")
        try exec("CREATE INDEX IF NOT EXISTS by_conv ON photo(conv, run)")
        try exec("CREATE INDEX IF NOT EXISTS by_tray ON photo(tray)")
        try exec("CREATE INDEX IF NOT EXISTS by_new ON photo(new_id)")
        try exec("CREATE TABLE IF NOT EXISTS setting(key TEXT PRIMARY KEY, value BLOB)")
        try exec("CREATE TABLE IF NOT EXISTS log(n INTEGER PRIMARY KEY AUTOINCREMENT, at REAL, id TEXT, what TEXT)")
    }
    deinit { sqlite3_close_v2(db) }

    // MARK: SQLite

    enum Value { case text(String?), int(Int64), real(Double?), blob(Data?) }

    private func problem() -> LedgerError { LedgerError(message: String(cString: sqlite3_errmsg(db))) }
    private func exec(_ sql: String) throws { guard sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK else { throw problem() } }

    private func run(_ sql: String, _ args: [Value] = [], row: (OpaquePointer) -> Void = { _ in }) throws {
        var s: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &s, nil) == SQLITE_OK, let s else { throw problem() }
        defer { sqlite3_finalize(s) }
        let copy = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for (i, a) in args.enumerated() {
            let n = Int32(i + 1)
            switch a {
            case .text(let t?): sqlite3_bind_text(s, n, t, -1, copy)
            case .int(let v): sqlite3_bind_int64(s, n, v)
            case .real(let v?): sqlite3_bind_double(s, n, v)
            case .blob(let d?): _ = d.withUnsafeBytes { sqlite3_bind_blob(s, n, $0.baseAddress, Int32(d.count), copy) }
            case .text(nil), .real(nil), .blob(nil): sqlite3_bind_null(s, n)
            }
        }
        while true {
            switch sqlite3_step(s) {
            case SQLITE_ROW: row(s)
            case SQLITE_DONE: return
            default: throw problem()
            }
        }
    }

    /// 一次提交。`durable`：等到真的落盘才返回。
    private func write(durable: Bool = false, _ body: () throws -> Void) throws {
        lock.lock(); defer { lock.unlock() }
        if durable { try exec("PRAGMA synchronous=FULL") }
        defer { if durable { try? exec("PRAGMA synchronous=NORMAL") } }
        try exec("BEGIN IMMEDIATE")
        do { try body(); try exec("COMMIT") } catch { try? exec("ROLLBACK"); throw error }
    }
    private func read<T>(_ sql: String, _ args: [Value] = [], _ map: (OpaquePointer) -> T) throws -> [T] {
        lock.lock(); defer { lock.unlock() }
        var out: [T] = []
        try run(sql, args) { out.append(map($0)) }
        return out
    }
    private static func text(_ s: OpaquePointer, _ i: Int32) -> String? { sqlite3_column_text(s, i).map { String(cString: $0) } }
    private static func real(_ s: OpaquePointer, _ i: Int32) -> Double? { sqlite3_column_type(s, i) == SQLITE_NULL ? nil : sqlite3_column_double(s, i) }
    private func note(_ id: String, _ what: String) throws {
        try run("INSERT INTO log(at,id,what) VALUES(?,?,?)", [.real(Date().timeIntervalSince1970), .text(id), .text(what)])
    }

    private static let columns = "id,name,taken,pixels,bytes,scan,conv,fail,new_id,new_bytes,content_id,still_hash,video_hash,sound,must_keep,notes,tray,saving_since"
    private static func item(_ s: OpaquePointer) -> Item {
        let int = { sqlite3_column_int64(s, $0) }
        return Item(id: text(s, 0) ?? "", name: text(s, 1) ?? "", taken: real(s, 2).map(Date.init(timeIntervalSince1970:)),
                    pixels: Int(int(3)), bytes: int(4), scan: ScanState(rawValue: Int(int(5))) ?? .waiting,
                    convert: ConvertState(rawValue: Int(int(6))) ?? .none, fail: text(s, 7).flatMap(FailReason.init(rawValue:)),
                    newID: text(s, 8), newBytes: int(9), contentID: text(s, 10), stillHash: text(s, 11), videoHash: text(s, 12),
                    soundTracks: Int(int(13)), mustKeep: int(14) != 0,
                    notes: text(s, 15).flatMap { try? JSONDecoder().decode([Core.Note].self, from: Data($0.utf8)) } ?? [],
                    tray: TrayState(rawValue: Int(int(16))) ?? .none, savingSince: real(s, 17).map(Date.init(timeIntervalSince1970:)))
    }
    private func items(_ rest: String, _ args: [Value] = []) throws -> [Item] {
        try read("SELECT \(Self.columns) FROM photo \(rest)", args, Self.item)
    }
    private func inList(_ ids: [String]) -> String { "(" + ids.map { _ in "?" }.joined(separator: ",") + ")" }
    /// SQLite 一条语句的参数有上限，分批走。
    private func batches(_ ids: [String]) -> [[String]] { stride(from: 0, to: ids.count, by: 500).map { Array(ids[$0..<min($0 + 500, ids.count)]) } }

    // MARK: 设置

    public func setting(_ key: String) -> Data? { (try? read("SELECT value FROM setting WHERE key=?", [.text(key)]) { s in
        sqlite3_column_blob(s, 0).map { Data(bytes: $0, count: Int(sqlite3_column_bytes(s, 0))) } })?.first ?? nil }
    public func set(_ key: String, _ value: Data?) throws {
        try write {
            if let value { try run("INSERT INTO setting VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [.text(key), .blob(value)]) }
            else { try run("DELETE FROM setting WHERE key=?", [.text(key)]) }
        }
    }
    func value<T: Codable>(_ key: String, _ type: T.Type = T.self) -> T? { setting(key).flatMap { try? JSONDecoder().decode([T].self, from: $0).first } }
    func set<T: Codable>(_ key: String, to value: T?) throws { try set(key, value.map { try JSONEncoder().encode([$0]) } as Data?) }

    // MARK: 扫描

    /// 已经在账上的不动：每张只查一次。
    /// `outside`：名字不像三星拍的，只记个数，用户点“全都查一遍”才查。
    /// 从“最近删除”里放回来的、以前看不见现在又看得见的，重新算进来。
    public func addCandidates(_ list: [AssetInfo], outside: Bool = false) throws {
        guard !list.isEmpty else { return }
        try write {
            for a in list {
                try run("""
                INSERT INTO photo(id,name,taken,pixels,scan,wide) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET
                  scan=CASE WHEN scan<>\(ScanState.gone.rawValue) THEN scan WHEN conv=\(ConvertState.done.rawValue) THEN \(ScanState.found.rawValue) ELSE excluded.scan END,
                  conv=CASE WHEN conv=\(ConvertState.failed.rawValue) AND fail='missing' THEN \(ConvertState.none.rawValue) ELSE conv END,
                  tray=CASE WHEN tray=\(TrayState.deleted.rawValue) THEN \(TrayState.kept.rawValue) ELSE tray END
                WHERE scan=\(ScanState.gone.rawValue) OR conv=\(ConvertState.failed.rawValue) AND fail='missing'
                """, [.text(a.id), .text(a.filename), .real(a.taken?.timeIntervalSince1970), .int(Int64(a.pixels)), .int(Int64((outside ? ScanState.outside : .waiting).rawValue)), .int(outside ? 1 : 0)])
            }
        }
    }
    /// 名字不像的也查：全部排进来。
    public func includeOutside() throws { try write { try run("UPDATE photo SET scan=\(ScanState.waiting.rawValue) WHERE scan=\(ScanState.outside.rawValue)") } }
    public func waiting(limit: Int) throws -> [Item] { try items("WHERE scan=\(ScanState.waiting.rawValue) ORDER BY wide, taken LIMIT \(limit)") }
    /// `pass`：这一轮已经试过、没取下来的不再试。
    /// `wide`：名字不像三星拍的那一批，单独问、单独查。
    public func cloudWaiting(pass: Int, wide: Bool, limit: Int) throws -> [Item] {
        try items("WHERE scan=\(ScanState.cloud.rawValue) AND skip<>? AND wide=? ORDER BY taken LIMIT \(limit)", [.int(Int64(pass)), .int(wide ? 1 : 0)])
    }
    public func skipCloud(_ id: String, pass: Int) throws { try write { try run("UPDATE photo SET skip=? WHERE id=?", [.int(Int64(pass)), .text(id)]) } }
    public func setScan(_ id: String, _ state: ScanState, bytes: Int64? = nil) throws {
        try write {
            try run("UPDATE photo SET scan=? WHERE id=?", [.int(Int64(state.rawValue)), .text(id)])
            if let bytes { try run("UPDATE photo SET bytes=? WHERE id=?", [.int(bytes), .text(id)]) }
        }
    }

    /// 读不出来的再给一次机会（用户点“再查一遍”时）。
    public func retryUnreadable() throws { try write { try run("UPDATE photo SET scan=\(ScanState.waiting.rawValue) WHERE scan=\(ScanState.unreadable.rawValue)") } }

    // MARK: 转换

    /// 找到了、还没转（也没失败）的。
    public func found(limit: Int = -1) throws -> [Item] {
        try items("WHERE scan=\(ScanState.found.rawValue) AND conv=\(ConvertState.none.rawValue) ORDER BY taken LIMIT \(limit)")
    }
    public func failed() throws -> [Item] { try items("WHERE conv=\(ConvertState.failed.rawValue) AND scan<>\(ScanState.gone.rawValue) ORDER BY taken") }
    public func item(_ id: String) throws -> Item? { try items("WHERE id=?", [.text(id)]).first }

    /// 排进这一批。只收找到了还没转的、和没转成的。
    public func queue(_ ids: [String], run number: Int) throws {
        try write(durable: true) {
            for b in batches(ids) {
                try run("UPDATE photo SET conv=\(ConvertState.queued.rawValue), run=\(number) WHERE scan=\(ScanState.found.rawValue) AND conv IN (\(ConvertState.none.rawValue),\(ConvertState.failed.rawValue)) AND id IN \(inList(b))", b.map { .text($0) })
            }
        }
    }
    /// 先把上次断在半路的核对清楚，再接着转。
    public func nextToConvert() throws -> Item? {
        try items("WHERE conv=\(ConvertState.saving.rawValue) ORDER BY taken LIMIT 1").first
            ?? items("WHERE conv=\(ConvertState.queued.rawValue) ORDER BY taken LIMIT 1").first
    }
    func queued() throws -> Int { try read("SELECT COUNT(*) FROM photo WHERE conv=\(ConvertState.queued.rawValue)") { Int(sqlite3_column_int64($0, 0)) }.first ?? 0 }
    public func clearQueue() throws { try write { try run("UPDATE photo SET conv=\(ConvertState.none.rawValue) WHERE conv=\(ConvertState.queued.rawValue)") } }

    /// 交给系统之前记下。调用方在它成功返回之后才让系统提交。
    public func beginSaving(_ id: String, _ p: SavePlan) throws {
        let notes = String(decoding: try JSONEncoder().encode(p.notes), as: UTF8.self)
        try write(durable: true) {
            try run("UPDATE photo SET conv=\(ConvertState.saving.rawValue), fail=NULL, new_id=?, content_id=?, still_hash=?, video_hash=?, new_bytes=?, sound=?, must_keep=?, notes=?, saving_since=? WHERE id=?",
                    [.text(p.newID), .text(p.contentID), .text(p.stillHash), .text(p.videoHash), .int(p.newBytes), .int(Int64(p.soundTracks)),
                     .int(p.mustKeep ? 1 : 0), .text(notes), .real(Date().timeIntervalSince1970), .text(id)])
            try note(id, "saving \(p.newID)")
        }
    }
    /// 核对过了。原片这时才进待删除；`extra` 里有话说的（或转换装不下的）不进。
    public func finish(_ id: String, extra: [Core.Note] = []) throws {
        guard let it = try item(id) else { return }
        let notes = String(decoding: try JSONEncoder().encode(it.notes + extra), as: UTF8.self)
        let keep = it.mustKeep || extra.contains { $0.important }
        try write(durable: true) {
            try run("UPDATE photo SET conv=\(ConvertState.done.rawValue), fail=NULL, must_keep=?, notes=?, tray=?, tray_at=? WHERE id=?",
                    [.int(keep ? 1 : 0), .text(notes), .int(Int64((keep ? TrayState.mustKeep : .undecided).rawValue)), .real(Date().timeIntervalSince1970), .text(id)])
            try note(id, keep ? "done, keep original" : "done")
        }
    }
    public func fail(_ id: String, _ reason: FailReason) throws {
        try write(durable: true) {
            try run("UPDATE photo SET conv=\(ConvertState.failed.rawValue), fail=? WHERE id=?", [.text(reason.rawValue), .text(id)])
            try note(id, "failed \(reason.rawValue)")
        }
    }
    /// 记过编号、但系统里没有：当没存过，重新排队。
    public func forgetSave(_ id: String) throws {
        try write(durable: true) {
            try run("UPDATE photo SET conv=\(ConvertState.queued.rawValue), new_id=NULL WHERE id=?", [.text(id)])
            try note(id, "save not found, again")
        }
    }
    public func setBytes(_ id: String, _ bytes: Int64) throws { try write { try run("UPDATE photo SET bytes=? WHERE id=?", [.int(bytes), .text(id)]) } }
    /// 这张新照片是不是已经算在别的原片名下。
    public func isClaimed(_ newID: String, notBy id: String) throws -> Bool {
        try !read("SELECT 1 FROM photo WHERE new_id=? AND id<>?", [.text(newID), .text(id)]) { _ in true }.isEmpty
    }
    /// 这些编号里，哪些是程序存进去的新照片。
    public func madeByUs(_ ids: [String]) throws -> Set<String> {
        var out = Set<String>()
        for b in batches(ids) { out.formUnion(try read("SELECT new_id FROM photo WHERE new_id IN \(inList(b))", b.map { .text($0) }) { Self.text($0, 0) ?? "" }) }
        return out
    }

    // MARK: 待删除

    /// 等着决定的（含标了要删的）。
    public func tray() throws -> [Item] { try items("WHERE tray IN (\(TrayState.undecided.rawValue),\(TrayState.marked.rawValue)) AND conv=\(ConvertState.done.rawValue) AND must_keep=0 ORDER BY taken") }
    public func mustKeep() throws -> [Item] { try items("WHERE tray IN (\(TrayState.mustKeep.rawValue),\(TrayState.lost.rawValue)) ORDER BY taken") }
    /// 已经交给系统删、还没有结果的。
    private var handed = Set<String>()

    /// 只在“没决定、标了、留着”之间改。必须留的和已经删掉的改不动。
    /// 返回来不及改的：它们已经交给系统、确认框已经弹出来了。
    @discardableResult public func setTray(_ all: [String], _ state: TrayState) throws -> [String] {
        guard [.undecided, .marked, .kept].contains(state) else { return [] }
        var late: [String] = []
        try write(durable: true) {
            late = all.filter(handed.contains)
            let ids = all.filter { !handed.contains($0) }
            for b in batches(ids) {
                try run("UPDATE photo SET tray=\(state.rawValue), tray_at=\(Date().timeIntervalSince1970) WHERE must_keep=0 AND tray IN (\(TrayState.undecided.rawValue),\(TrayState.marked.rawValue),\(TrayState.kept.rawValue)) AND id IN \(inList(b))", b.map { .text($0) })
            }
        }
        return late
    }
    /// 交给系统的那一刻：按账本现在的样子再筛一遍，留下的同时记成“交出去了”。
    /// 和 `setTray` 用同一把锁，所以“留着”要么赶在前面、这里就不会有它，要么得到“来不及”，没有中间状态。
    /// `asked`：用户点“删掉”时每张的状态；后来取消了标记的也不删。
    func handOver(_ asked: [String: TrayState]) throws -> [String] {
        lock.lock(); defer { lock.unlock() }
        var now: [String: TrayState] = [:]
        try run("SELECT id,tray FROM photo WHERE tray IN (\(TrayState.undecided.rawValue),\(TrayState.marked.rawValue)) AND conv=\(ConvertState.done.rawValue) AND must_keep=0") { s in
            now[Self.text(s, 0) ?? ""] = TrayState(rawValue: Int(sqlite3_column_int64(s, 1)))
        }
        let go = asked.filter { id, was in now[id] == .marked || now[id] == .undecided && was == .undecided }.keys.sorted()
        handed.formUnion(go)
        return go
    }
    func takeBack(_ ids: [String]) { lock.lock(); handed.subtract(ids); lock.unlock() }

    public func recordDeleted(_ ids: [String]) throws {
        guard !ids.isEmpty else { return }
        try write(durable: true) {
            for b in batches(ids) {
                try run("UPDATE photo SET tray=\(TrayState.deleted.rawValue), scan=\(ScanState.gone.rawValue), tray_at=\(Date().timeIntervalSince1970) WHERE id IN \(inList(b))", b.map { .text($0) })
            }
            try note("", "deleted \(ids.count)")
        }
    }
    /// 新照片不在了：原片从待删除里拿出来，永远不再提删它。
    public func recordLost(_ ids: [String]) throws {
        guard !ids.isEmpty else { return }
        try write(durable: true) {
            for b in batches(ids) { try run("UPDATE photo SET tray=\(TrayState.lost.rawValue) WHERE id IN \(inList(b))", b.map { .text($0) }) }
        }
    }
    /// 相册说删掉了的：还没转过的划掉。
    public func recordRemoved(_ ids: [String]) throws {
        guard !ids.isEmpty else { return }
        try write { for b in batches(ids) { try run("UPDATE photo SET scan=\(ScanState.gone.rawValue) WHERE conv IN (\(ConvertState.none.rawValue),\(ConvertState.failed.rawValue)) AND id IN \(inList(b))", b.map { .text($0) }) } }
    }
    public func log(_ what: String) { try? write(durable: true) { try note("", what) } }
    /// 还没转、又不在相册里了的。
    public func recordGone(_ ids: [String]) throws {
        guard !ids.isEmpty else { return }
        try write { for b in batches(ids) { try run("UPDATE photo SET scan=\(ScanState.gone.rawValue) WHERE id IN \(inList(b))", b.map { .text($0) }) } }
    }
    /// 要核对还在不在的：（原片, 新照片, 待删除状态）。
    func toReconcile() throws -> [(id: String, newID: String?, tray: TrayState)] {
        try read("SELECT id,new_id,tray FROM photo WHERE tray IN (\(TrayState.undecided.rawValue),\(TrayState.marked.rawValue),\(TrayState.mustKeep.rawValue)) OR (scan IN (\(ScanState.found.rawValue),\(ScanState.cloud.rawValue)) AND conv IN (\(ConvertState.none.rawValue),\(ConvertState.failed.rawValue)))") {
            (Self.text($0, 0) ?? "", Self.text($0, 1), TrayState(rawValue: Int(sqlite3_column_int64($0, 2))) ?? .none)
        }
    }

    // MARK: 数数

    struct Counts: Sendable {
        var candidates = 0, waiting = 0, cloud = 0, cloudBytes: Int64 = 0, wideCloud = 0, wideCloudBytes: Int64 = 0, outside = 0, wide = 0, otherBrand = 0, found = 0, foundBytes: Int64 = 0, unreadable = 0
        var first: Date?, last: Date?
        var tray = 0, trayBytes: Int64 = 0, marked = 0, markedBytes: Int64 = 0, kept = 0, mustKeep = 0, failed = 0, retryable = 0, done = 0, pending = 0
    }
    func counts() throws -> Counts {
        var c = Counts()
        let open = "conv=\(ConvertState.done.rawValue) AND must_keep=0 AND tray IN (\(TrayState.undecided.rawValue),\(TrayState.marked.rawValue))"
        let found = "scan=\(ScanState.found.rawValue) AND conv=\(ConvertState.none.rawValue)"
        _ = try read("""
        SELECT TOTAL(scan<>\(ScanState.outside.rawValue)), TOTAL(scan=\(ScanState.waiting.rawValue)), TOTAL(scan=\(ScanState.cloud.rawValue) AND wide=0), TOTAL(CASE WHEN scan=\(ScanState.cloud.rawValue) AND wide=0 THEN bytes END),
          TOTAL(\(found)), TOTAL(CASE WHEN \(found) THEN bytes END), TOTAL(scan=\(ScanState.unreadable.rawValue)),
          MIN(CASE WHEN \(found) THEN taken END), MAX(CASE WHEN \(found) THEN taken END),
          TOTAL(\(open)), TOTAL(CASE WHEN \(open) THEN bytes END), TOTAL(\(open) AND tray=\(TrayState.marked.rawValue)), TOTAL(CASE WHEN \(open) AND tray=\(TrayState.marked.rawValue) THEN bytes END),
          TOTAL(tray=\(TrayState.kept.rawValue)), TOTAL(tray IN (\(TrayState.mustKeep.rawValue),\(TrayState.lost.rawValue))),
          TOTAL(conv=\(ConvertState.failed.rawValue) AND scan<>\(ScanState.gone.rawValue)), TOTAL(conv=\(ConvertState.done.rawValue)), TOTAL(conv IN (\(ConvertState.queued.rawValue),\(ConvertState.saving.rawValue))),
          TOTAL(conv=\(ConvertState.failed.rawValue) AND scan<>\(ScanState.gone.rawValue) AND fail NOT IN ('damaged','unsupported','missing')),
          TOTAL(scan=\(ScanState.cloud.rawValue) AND wide=1), TOTAL(CASE WHEN scan=\(ScanState.cloud.rawValue) AND wide=1 THEN bytes END), TOTAL(scan=\(ScanState.outside.rawValue)), TOTAL(wide=1 AND scan<>\(ScanState.outside.rawValue)), TOTAL(scan=\(ScanState.otherBrand.rawValue))
        FROM photo WHERE scan<>\(ScanState.gone.rawValue) OR conv=\(ConvertState.done.rawValue)
        """) { s in
            let n = { Int(sqlite3_column_int64(s, $0)) }, b = { sqlite3_column_int64(s, $0) }
            c.candidates = n(0); c.waiting = n(1); c.cloud = n(2); c.cloudBytes = b(3); c.found = n(4); c.foundBytes = b(5); c.unreadable = n(6)
            c.first = Self.real(s, 7).map(Date.init(timeIntervalSince1970:)); c.last = Self.real(s, 8).map(Date.init(timeIntervalSince1970:))
            c.tray = n(9); c.trayBytes = b(10); c.marked = n(11); c.markedBytes = b(12); c.kept = n(13); c.mustKeep = n(14); c.failed = n(15); c.done = n(16); c.pending = n(17); c.retryable = n(18)
            c.wideCloud = n(19); c.wideCloudBytes = b(20); c.outside = n(21); c.wide = n(22); c.otherBrand = n(23)
        }
        return c
    }
    struct RunCounts: Sendable { var total = 0, done = 0, failed = 0, stopped = 0, mustKeep = 0, unmatched = 0 }
    func runCounts(_ number: Int) throws -> RunCounts {
        var r = RunCounts()
        _ = try read("SELECT COUNT(*), TOTAL(conv=\(ConvertState.done.rawValue)), TOTAL(conv=\(ConvertState.failed.rawValue)), TOTAL(conv=\(ConvertState.none.rawValue)), TOTAL(conv=\(ConvertState.done.rawValue) AND must_keep=1), TOTAL(conv=\(ConvertState.done.rawValue) AND instr(notes,'\"detail_')>0) FROM photo WHERE run=?", [.int(Int64(number))]) { s in
            let n = { Int(sqlite3_column_int64(s, $0)) }
            r.total = n(0); r.done = n(1); r.failed = n(2); r.stopped = n(3); r.mustKeep = n(4); r.unmatched = n(5)
        }
        return r
    }
    /// 按转的顺序，前几张放得下 `room` 个字节。
    public func fitting(_ ids: Set<String>?, room: Int64) throws -> [String] {
        var left = room, out: [String] = []
        for i in try found() where ids?.contains(i.id) ?? true {
            guard left >= i.bytes else { break }
            left -= i.bytes; out.append(i.id)
        }
        return out
    }
}
