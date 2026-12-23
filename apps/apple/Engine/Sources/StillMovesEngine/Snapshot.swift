import Foundation

/// 扫描现在在干什么。
public enum ScanPhase: Sendable, Equatable, Codable {
    case idle, listing, local
    /// 手机里的查完了，等用户决定要不要查 iCloud 的。
    case askCloud
    case cloud, paused, waitingWiFi, offline, noSpace, done
    public var isWorking: Bool { [.listing, .local, .cloud].contains(self) }
}

/// 一批转换怎么停的。
public enum RunEnd: String, Codable, Sendable { case finished, stopped, noSpace, denied }

/// 最近一批转换。
public struct RunInfo: Sendable, Equatable {
    public var total: Int
    public var done: Int
    public var failed: Int
    /// 停下以后没轮到的。
    public var stopped: Int
    /// 转好了、但原片必须留的。
    public var mustKeep: Int
    /// 时间、地点、收藏或相册没能补成和原片一样的。
    public var unmatched = 0
    public var running: Bool
    public var end: RunEnd?
    /// 用户看过结果、离开了。
    public var seen: Bool
    public init(total: Int, done: Int, failed: Int = 0, stopped: Int = 0, mustKeep: Int = 0, unmatched: Int = 0, running: Bool, end: RunEnd? = nil, seen: Bool = false) {
        self.total = total; self.done = done; self.failed = failed; self.stopped = stopped; self.mustKeep = mustKeep; self.unmatched = unmatched
        self.running = running; self.end = end; self.seen = seen
    }
}

/// 界面要的全部数字，一次一份。
public struct Snapshot: Sendable, Equatable {
    public var access: LibraryAccess = .unknown
    public var libraryCount = 0
    public var candidates = 0
    public var checked = 0
    public var phase: ScanPhase = .idle
    /// 这次是接着上次的查：上次停在第几张。
    public var resumedAt: Int?
    public var found = 0
    public var foundBytes: Int64 = 0
    public var firstDate: Date?
    public var lastDate: Date?
    public var samples: [Item] = []
    public var cloudLeft = 0
    public var cloudBytes: Int64 = 0
    public var cloudBytesKnown = true
    /// 名字不像三星拍的、在 iCloud 里的，单独算。
    public var wideCloud = 0
    public var wideCloudBytes: Int64 = 0
    /// 现在问的、等的、查的是不是这一批。
    public var onWide = false
    /// 名字不像三星拍的、还没查的。
    public var outside = 0
    /// 名字不像、但已经排进来查的。
    public var wide = 0
    /// 别的牌子的动态照片，这一版不转。
    public var otherBrand = 0
    public var downloaded: Int64 = 0
    public var unreadable = 0
    public var lastScan: Date?
    public var run: RunInfo?
    public var failed = 0
    /// 没成的里面，再试有用的（会动的那段坏了、格式不支持的，再试也没用）。
    public var retryable = 0
    public var converted = 0
    public var tray = 0
    public var trayBytes: Int64 = 0
    public var marked = 0
    public var kept = 0
    public var mustKeep = 0
    public var freeBytes: Int64 = 0
    public var network = NetworkState(online: true, metered: false)
    public init() {}
}
