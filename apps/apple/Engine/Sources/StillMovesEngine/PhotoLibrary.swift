import Foundation

public enum LibraryAccess: Sendable, Equatable { case unknown, none, limited, full }

/// 相册里的一张图，扫描只用得到这些。
public struct AssetInfo: Sendable, Equatable {
    public var id: String
    public var filename: String
    public var taken: Date?
    public var isLive: Bool
    public var pixels: Int
    public init(id: String, filename: String, taken: Date?, isLive: Bool = false, pixels: Int = 0) {
        self.id = id; self.filename = filename; self.taken = taken; self.isLive = isLive; self.pixels = pixels
    }
}

public struct AssetPage: Sendable {
    public var assets: [AssetInfo]
    /// 从哪里接着列；nil 是列完了。
    public var next: Data?
    public init(assets: [AssetInfo], next: Data?) { self.assets = assets; self.next = next }
}

public struct LibraryChanges: Sendable {
    /// 新增或改过的。
    public var touched: [String]
    public var deleted: [String]
    public var token: Data
    public init(touched: [String], deleted: [String], token: Data) { self.touched = touched; self.deleted = deleted; self.token = token }
}

/// 现在的样子，用来核对。
public struct AssetFacts: Sendable, Equatable {
    public var isLive: Bool
    public var hasPhoto: Bool
    public var hasPairedVideo: Bool
    /// 在相册里改过（裁剪、滤镜……）。
    public var edited: Bool
    public var width: Int
    public var height: Int
    public var taken: Date?
    public var latitude: Double?
    public var longitude: Double?
    public var favorite = false
    /// 所在的用户相册。
    public var albums: Set<String> = []
    public init(isLive: Bool, hasPhoto: Bool = true, hasPairedVideo: Bool, edited: Bool = false, width: Int = 0, height: Int = 0, taken: Date? = nil, latitude: Double? = nil, longitude: Double? = nil, favorite: Bool = false, albums: Set<String> = []) {
        self.isLive = isLive; self.hasPhoto = hasPhoto; self.hasPairedVideo = hasPairedVideo; self.edited = edited
        self.width = width; self.height = height; self.taken = taken; self.latitude = latitude; self.longitude = longitude; self.favorite = favorite; self.albums = albums
    }
}

public enum LibraryError: Error, Sendable, Equatable {
    /// 原图在 iCloud，这次不许联网。
    case needsNetwork
    /// 要联网取，没取到。
    case network
    case noSpace
    case missing
    case denied
    case tokenExpired
    case other(String)
}

public enum DeleteOutcome: Sendable, Equatable { case finished, denied }

/// 相册。真的实现是 `SystemPhotoLibrary`，测试里换成假的。
public protocol PhotoLibrary: Sendable {
    func access() -> LibraryAccess
    func countImages() async throws -> Int
    func changeToken() async throws -> Data
    /// 一页一页地列图片，不含已经是实况的也要列出来（由引擎跳过）。
    func listImages(from cursor: Data?, limit: Int) async throws -> AssetPage
    func images(ids: [String]) async throws -> [AssetInfo]
    func changes(since token: Data) async throws -> LibraryChanges
    /// 原图多大。旧系统不报，是 nil。
    func sizeOfOriginal(_ id: String) async -> Int64?
    /// 把原图原样写到 `file`。
    func copyOriginal(_ id: String, to file: URL, network: Bool) async throws
    /// 另存一张实况照片，带上原片的时间、地点、收藏、所在的用户相册。
    /// `willCreate` 在提交给系统之前调用，参数是新照片的编号；它抛错就不提交。
    func saveLivePhoto(still: URL, video: URL, name: String, like original: String, willCreate: @escaping @Sendable (String) throws -> Void) async throws
    /// 和原片同一时间拍的实况照片（用来找“已经存过、但账上没有”的那张）。
    func livePhotos(takenLike original: String) async throws -> [LiveCandidate]
    /// 照原片补上新照片缺的这几样，只写 `what` 里列的。
    func fill(_ what: Set<Detail>, of id: String, from original: String) async throws
    /// 交给系统删之前的最后一眼，在交名单的那一刻叫，所以不能等：新照片还在、还是实况、没被改过，原片还在、没被改过。
    /// 返回不满足的和为什么。只看相册里的记录，不重读文件。
    func lastCheck(_ pairs: [(original: String, new: String)]) -> [String: Withheld]
    func copyLivePhoto(_ id: String, still: URL, video: URL, network: Bool) async throws
    func facts(_ id: String) async throws -> AssetFacts?
    /// 这些里面还在相册里的。
    func existing(_ ids: [String]) async throws -> Set<String>
}

public enum Detail: String, Sendable { case time, place, favorite, album }

public struct LiveCandidate: Sendable, Equatable {
    public var id: String
    public var filename: String?
    public init(id: String, filename: String?) { self.id = id; self.filename = filename }
}

/// 真正叫系统删除的那一步。只有 `OriginalRemover` 用它，而且只由用户点的按钮触发。
public protocol DeletionGateway: Sendable {
    /// 弹一次系统的确认框。`lastLook` 必须在把名单交给系统的那一刻才叫，只删它答应的；
    /// 它答应过的就算交出去了，之后再点“留着”会被告知来不及。一张都没答应就什么也不做。
    func requestDelete(_ ids: [String], lastLook: @escaping @Sendable ([String]) -> [String]) async throws -> DeleteOutcome
}

public struct NetworkState: Sendable, Equatable {
    public var online: Bool
    /// 在用流量或个人热点。
    public var metered: Bool
    public init(online: Bool, metered: Bool) { self.online = online; self.metered = metered }
}

/// 手机的情况：网络和剩余空间。
public protocol DeviceStatus: Sendable {
    func network() -> NetworkState
    func freeBytes() -> Int64
}
