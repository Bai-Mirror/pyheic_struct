import CoreLocation
import Foundation
import Photos

/// 系统相册。
public final class SystemPhotoLibrary: PhotoLibrary, DeletionGateway, @unchecked Sendable {
    private let lock = NSLock()
    /// 正在列的那次的结果，翻页时不用重新查。
    private var listing: (result: PHFetchResult<PHAsset>, at: Int, cursor: Data)?
    /// iCloud 取图这么久一点进展都没有，就当网断了。
    private let stall: TimeInterval

    public init(stall: TimeInterval = 60) { self.stall = stall }

    public func access() -> LibraryAccess {
        switch PHPhotoLibrary.authorizationStatus(for: .readWrite) {
        case .authorized: .full
        case .limited: .limited
        case .notDetermined: .unknown
        default: .none
        }
    }

    // MARK: 列

    private func images() -> PHFetchOptions {
        let o = PHFetchOptions()
        o.wantsIncrementalChangeDetails = false
        o.includeAssetSourceTypes = [.typeUserLibrary]
        if #available(iOS 27, macOS 27, *) { o.prefetchAssetExtendedMetadata = true }
        return o
    }
    public func countImages() async throws -> Int { PHAsset.fetchAssets(with: .image, options: images()).count }

    public func changeToken() async throws -> Data { try Self.pack(PHPhotoLibrary.shared().currentChangeToken) }
    private static func pack(_ t: PHPersistentChangeToken) throws -> Data { try NSKeyedArchiver.archivedData(withRootObject: t, requiringSecureCoding: true) }

    /// 按拍摄时间列；记住停在哪个时间、这个时间已经列了几张。
    private struct Cursor: Codable { var taken: Date?; var skip: Int }

    public func listImages(from cursor: Data?, limit: Int) async throws -> AssetPage {
        let (result, start) = lock.withLock { () -> (PHFetchResult<PHAsset>, Int) in
            if let cursor, let l = listing, l.cursor == cursor { return (l.result, l.at) }
            let c = cursor.flatMap { try? JSONDecoder().decode(Cursor.self, from: $0) }
            let o = images()
            o.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: true)]
            if let t = c?.taken { o.predicate = NSPredicate(format: "creationDate >= %@", t as NSDate) }
            return (PHAsset.fetchAssets(with: .image, options: o), c?.skip ?? 0)
        }
        let end = min(start + limit, result.count)
        guard start < end else { lock.withLock { listing = nil }; return AssetPage(assets: [], next: nil) }
        let page = autoreleasepool { result.objects(at: IndexSet(integersIn: start..<end)).map(Self.info) }
        guard end < result.count, let last = page.last else { lock.withLock { listing = nil }; return AssetPage(assets: page, next: nil) }
        var i = end - 1, same = 0
        while i >= 0, result.object(at: i).creationDate == last.taken { same += 1; i -= 1 }
        // 没有拍摄时间的排在最前面；游标落在它们中间时从头数
        let next = try JSONEncoder().encode(Cursor(taken: last.taken, skip: same))
        lock.withLock { listing = (result, end, next) }
        return AssetPage(assets: page, next: next)
    }
    public func images(ids: [String]) async throws -> [AssetInfo] {
        guard !ids.isEmpty else { return [] }
        let r = PHAsset.fetchAssets(withLocalIdentifiers: ids, options: images())
        return autoreleasepool { r.objects(at: IndexSet(integersIn: 0..<r.count)).filter { $0.mediaType == .image }.map(Self.info) }
    }
    private static func info(_ a: PHAsset) -> AssetInfo {
        AssetInfo(id: a.localIdentifier, filename: a.mediaSubtypes.contains(.photoLive) ? "" : filename(a) ?? "", taken: a.creationDate,
                  isLive: a.mediaSubtypes.contains(.photoLive), pixels: a.pixelWidth * a.pixelHeight)
    }
    private static func filename(_ a: PHAsset) -> String? {
        if #available(iOS 27, macOS 27, *) { return a.extendedMetadata.originalFilename }
        return photo(a)?.originalFilename
    }
    public func changes(since token: Data) async throws -> LibraryChanges {
        guard let t = try? NSKeyedUnarchiver.unarchivedObject(ofClass: PHPersistentChangeToken.self, from: token) else { throw LibraryError.tokenExpired }
        do {
            var touched = Set<String>(), deleted = Set<String>(), last = token
            for change in try PHPhotoLibrary.shared().fetchPersistentChanges(since: t) {
                let d = try change.changeDetails(for: .asset)
                touched.formUnion(d.insertedLocalIdentifiers); touched.formUnion(d.updatedLocalIdentifiers); deleted.formUnion(d.deletedLocalIdentifiers)
                last = try Self.pack(change.changeToken)
            }
            return LibraryChanges(touched: Array(touched.subtracting(deleted)), deleted: Array(deleted), token: last)
        } catch let e as PHPhotosError where e.code == .persistentChangeTokenExpired || e.code == .persistentChangeDetailsUnavailable { throw LibraryError.tokenExpired }
        catch { throw Self.translate(error) }
    }

    // MARK: 取

    private static func asset(_ id: String) -> PHAsset? {
        let o = PHFetchOptions(); o.includeHiddenAssets = true
        return PHAsset.fetchAssets(withLocalIdentifiers: [id], options: o).firstObject
    }
    private static func photo(_ a: PHAsset) -> PHAssetResource? { PHAssetResource.assetResources(for: a).first { $0.type == .photo } }

    public func sizeOfOriginal(_ id: String) async -> Int64? {
        guard #available(iOS 27, macOS 27, *), let a = Self.asset(id), let n = Self.photo(a)?.dataSize else { return nil }
        return Int64(n)
    }
    public func copyOriginal(_ id: String, to file: URL, network: Bool) async throws {
        guard let a = Self.asset(id) else { throw LibraryError.missing }
        guard let r = Self.photo(a) else { throw LibraryError.other("no photo resource") }
        try await copy(r, to: file, network: network)
    }
    public func copyLivePhoto(_ id: String, still: URL, video: URL, network: Bool) async throws {
        guard let a = Self.asset(id) else { throw LibraryError.missing }
        let all = PHAssetResource.assetResources(for: a)
        guard let s = all.first(where: { $0.type == .photo }), let v = all.first(where: { $0.type == .pairedVideo }) else { throw LibraryError.other("not a pair") }
        try await copy(s, to: still, network: network)
        try await copy(v, to: video, network: network)
    }

    private func copy(_ r: PHAssetResource, to file: URL, network: Bool) async throws {
        let o = PHAssetResourceRequestOptions(); o.isNetworkAccessAllowed = network
        guard network else {
            do { try await PHAssetResourceManager.default().writeData(for: r, toFile: file, options: o) } catch { throw Self.translate(error) }
            return
        }
        // 要联网时自己接数据：能看进展，卡住了能取消
        guard FileManager.default.createFile(atPath: file.path, contents: nil) else { throw LibraryError.noSpace }
        let sink = try Sink(file)
        o.progressHandler = { _ in sink.touch() }
        let manager = PHAssetResourceManager.default()
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
                sink.onFinish = { done.resume(with: $0) }
                let request = manager.requestData(for: r, options: o) { sink.write($0) } completionHandler: { e in
                    sink.finish(e.map { .failure(Self.translate($0)) } ?? .success(()))
                }
                sink.watch(stall) { manager.cancelDataRequest(request) }
            }
        } onCancel: { sink.stop() }
    }

    private final class Sink: @unchecked Sendable {
        private let lock = NSLock(), handle: FileHandle
        private var last = Date(), failure: Error?, finished = false, stopped = false
        var onFinish: ((Result<Void, Error>) -> Void)?
        init(_ file: URL) throws { handle = try FileHandle(forWritingTo: file) }
        func stop() { lock.withLock { stopped = true } }
        func touch() { lock.withLock { last = Date() } }
        func write(_ d: Data) { lock.withLock { last = Date(); if failure == nil, !finished { do { try handle.write(contentsOf: d) } catch { failure = SystemPhotoLibrary.translate(error) } } } }
        func finish(_ r: Result<Void, Error>) {
            let (first, bad) = lock.withLock { let f = !finished; finished = true; if f { try? handle.close() }; return (f, failure) }
            if first { onFinish?(bad.map { .failure($0) } ?? r) }
        }
        func watch(_ limit: TimeInterval, cancel: @escaping @Sendable () -> Void) {
            Task.detached(priority: .userInitiated) { [weak self] in
                while let self, !self.lock.withLock({ self.finished }) {
                    if self.lock.withLock({ self.stopped || Date().timeIntervalSince(self.last) > limit }) { cancel(); self.finish(.failure(LibraryError.network)); return }
                    try? await Task.sleep(for: .milliseconds(300))
                }
            }
        }
    }

    static func translate(_ error: Error) -> LibraryError {
        if let e = error as? LibraryError { return e }
        let e = error as NSError
        if e.domain == PHPhotosErrorDomain {
            switch PHPhotosError.Code(rawValue: e.code) {
            case .networkAccessRequired: return .needsNetwork
            case .networkError: return .network
            case .notEnoughSpace: return .noSpace
            case .identifierNotFound: return .missing
            case .accessUserDenied, .accessRestricted: return .denied
            default: break
            }
        }
        if e.domain == NSCocoaErrorDomain && e.code == NSFileWriteOutOfSpaceError || e.domain == NSPOSIXErrorDomain && e.code == Int(ENOSPC) { return .noSpace }
        if e.domain == NSURLErrorDomain { return .network }
        if let under = e.userInfo[NSUnderlyingErrorKey] as? NSError, case let u = translate(under), u != .other(Self.word(under)) { return u }
        return .other(word(e))
    }
    private static func word(_ e: NSError) -> String { "\(e.domain) \(e.code)" }

    // MARK: 存

    public func saveLivePhoto(still: URL, video: URL, name: String, like original: String, willCreate: @escaping @Sendable (String) throws -> Void) async throws {
        guard let old = Self.asset(original) else { throw LibraryError.missing }
        let refused = Box<Error?>(nil), collections = Box(Self.albums(of: old))
        if #available(iOS 27, macOS 27, *) { _ = old.extendedMetadata.caption }
        do {
            try await PHPhotoLibrary.shared().performChanges {
                let new = PHAssetCreationRequest.forAsset()
                // 先记账。记不下来就不给文件，这次提交会整个失败，相册里什么都不会多
                guard let mark = new.placeholderForCreatedAsset else { refused.value = LibraryError.other("no placeholder"); return }
                do { try willCreate(mark.localIdentifier) } catch { refused.value = error; return }
                let a = PHAssetResourceCreationOptions(), b = PHAssetResourceCreationOptions()
                a.originalFilename = "\(name).\(still.pathExtension)"; b.originalFilename = "\(name).\(video.pathExtension)"
                new.addResource(with: .photo, fileURL: still, options: a)
                new.addResource(with: .pairedVideo, fileURL: video, options: b)
                new.creationDate = old.creationDate; new.location = old.location; new.isFavorite = old.isFavorite
                if old.isHidden { new.isHidden = true }
                if #available(iOS 27, macOS 27, *) {
                    if let c = old.extendedMetadata.caption, !c.isEmpty { new.caption = c }
                    for k in old.extendedMetadata.keywords { new.addKeyword(k) }
                    new.rating = old.rating
                }
                for c in collections.value { PHAssetCollectionChangeRequest(for: c)?.addAssets([mark] as NSArray) }
            }
        } catch { throw refused.value ?? Self.translate(error) }
        if let e = refused.value { throw e }
    }
    private static func albums(of a: PHAsset) -> [PHAssetCollection] {
        var out: [PHAssetCollection] = []
        PHAssetCollection.fetchAssetCollectionsContaining(a, with: .album, options: nil).enumerateObjects { c, _, _ in
            if c.assetCollectionSubtype == .albumRegular, c.canPerform(.addContent) { out.append(c) }
        }
        return out
    }
    public func fill(_ what: Set<Detail>, of id: String, from original: String) async throws {
        guard let new = Self.asset(id), let old = Self.asset(original), new.localIdentifier != old.localIdentifier else { throw LibraryError.missing }
        let have = Set(Self.albums(of: new).map(\.localIdentifier)), pair = Box((new, old)), missing = Box(what.contains(.album) ? Self.albums(of: old).filter { !have.contains($0.localIdentifier) } : [])
        do {
            try await PHPhotoLibrary.shared().performChanges {
                let (new, old) = pair.value, r = PHAssetChangeRequest(for: new)
                if what.contains(.time) { r.creationDate = old.creationDate }
                if what.contains(.place) { r.location = old.location }
                if what.contains(.favorite) { r.isFavorite = true }
                for c in missing.value { PHAssetCollectionChangeRequest(for: c)?.addAssets([new] as NSArray) }
            }
        } catch { throw Self.translate(error) }
    }
    private final class Box<T>: @unchecked Sendable { var value: T; init(_ v: T) { value = v } }

    public func livePhotos(takenLike original: String) async throws -> [LiveCandidate] {
        guard let t = Self.asset(original)?.creationDate else { return [] }
        let o = PHFetchOptions()
        o.includeHiddenAssets = true
        o.predicate = NSPredicate(format: "creationDate >= %@ AND creationDate <= %@", t.addingTimeInterval(-1) as NSDate, t.addingTimeInterval(1) as NSDate)
        var out: [LiveCandidate] = []
        PHAsset.fetchAssets(with: .image, options: o).enumerateObjects { a, _, _ in if a.mediaSubtypes.contains(.photoLive) { out.append(LiveCandidate(id: a.localIdentifier, filename: Self.filename(a))) } }
        return out
    }

    // MARK: 核对和删

    public func facts(_ id: String) async throws -> AssetFacts? {
        guard let a = Self.asset(id) else { return nil }
        let kinds = Set(PHAssetResource.assetResources(for: a).map(\.type))
        return AssetFacts(isLive: a.mediaSubtypes.contains(.photoLive), hasPhoto: kinds.contains(.photo), hasPairedVideo: kinds.contains(.pairedVideo),
                          edited: a.hasAdjustments, width: a.pixelWidth, height: a.pixelHeight, taken: a.creationDate,
                          latitude: a.location?.coordinate.latitude, longitude: a.location?.coordinate.longitude,
                          favorite: a.isFavorite, albums: Set(Self.albums(of: a).map(\.localIdentifier)))
    }
    public func existing(_ ids: [String]) async throws -> Set<String> {
        guard access() == .full || access() == .limited else { throw LibraryError.denied }
        let o = PHFetchOptions(); o.includeHiddenAssets = true
        var out = Set<String>()
        PHAsset.fetchAssets(withLocalIdentifiers: ids, options: o).enumerateObjects { a, _, _ in out.insert(a.localIdentifier) }
        return out
    }
    public func lastCheck(_ pairs: [(original: String, new: String)]) -> [String: Withheld] {
        let o = PHFetchOptions(); o.includeHiddenAssets = true
        var all: [String: PHAsset] = [:], out: [String: Withheld] = [:]
        PHAsset.fetchAssets(withLocalIdentifiers: pairs.flatMap { [$0.original, $0.new] }, options: o).enumerateObjects { a, _, _ in all[a.localIdentifier] = a }
        for p in pairs {
            if let new = all[p.new] {
                if !new.mediaSubtypes.contains(.photoLive) || new.hasAdjustments { out[p.original] = .newPhotoBad }
                else if let old = all[p.original] { if old.hasAdjustments { out[p.original] = .editedSince } } else { out[p.original] = .hidden }
            } else { out[p.original] = .newPhotoGone }
        }
        return out
    }
    public func requestDelete(_ ids: [String], lastLook: @escaping @Sendable ([String]) -> [String]) async throws -> DeleteOutcome {
        let o = PHFetchOptions(); o.includeHiddenAssets = true
        var list: [PHAsset] = []
        PHAsset.fetchAssets(withLocalIdentifiers: ids, options: o).enumerateObjects { a, _, _ in if a.canPerform(.delete) { list.append(a) } }
        guard !list.isEmpty else { return .finished }
        let chosen = Box(list)
        do {
            try await PHPhotoLibrary.shared().performChanges {
                // 系统来取名单的这一刻才定下来；返回以后确认框就弹出来了
                let go = Set(lastLook(chosen.value.map(\.localIdentifier))), list = chosen.value.filter { go.contains($0.localIdentifier) }
                if !list.isEmpty { PHAssetChangeRequest.deleteAssets(list as NSArray) }
            }
            return .finished
        } catch let e as PHPhotosError where e.code == .userCancelled { return .denied }
    }
}
