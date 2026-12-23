import Foundation

/// 找和转。一次只干一件：有排队等着转的先转，否则查照片。
///
/// 规矩：
/// - 原片只读。这里没有任何删除相册照片的代码。
/// - 新照片的编号先进账本，再交给系统；存完重新取出来核对，过了才算成。
/// - 随时被杀，重新打开先核对断在半路的那张，不重复存。
public actor Engine {
    public nonisolated let ledger: Ledger
    let library: any PhotoLibrary
    let device: any DeviceStatus
    let work: URL
    let settle: Duration

    private var phase: ScanPhase = .idle
    private var task: Task<Void, Never>?
    private var again = false
    private var stopping = false
    private var fetching = false
    private var dropRest = false
    /// “这次用流量”：只管用户点了以后的那一轮查，查完、停下、去转别的都作废。转换从来不用它。
    private var cellularAsked = false
    private var cellularNow = false
    private var onWide = false
    private var cloudPass = 0
    private var libraryCount = 0
    /// 这次打开是接着上次的查，上次停在第几张。
    private var resumedAt: Int?
    private var fresh = true
    /// 用户点了要查；关掉“自动查新照片”以后只听这个。
    private var asked = false
    private var watchers: [UUID: AsyncStream<Snapshot>.Continuation] = [:]
    private var lastPublished = ContinuousClock.now - .seconds(10)

    /// 存完以后手机里至少要剩这么多，免得把手机塞满。
    public static let reserve: Int64 = 300 << 20

    /// `work`：放临时文件的地方，可以整个清掉。`settle`：重新打开后，等系统把上次没说完的存完，最多等多久。
    public init(library: any PhotoLibrary, device: any DeviceStatus, ledger: Ledger, work: URL, settle: Duration = .seconds(2)) {
        self.library = library; self.device = device; self.ledger = ledger; self.work = work; self.settle = settle
        try? FileManager.default.removeItem(at: work)
        try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
    }

    // MARK: 设置

    public var wifiOnly: Bool { ledger.value("wifiOnly") ?? true }
    public func setWifiOnly(_ on: Bool) { try? ledger.set("wifiOnly", to: on); wake() }
    public var autoScan: Bool { ledger.value("auto") ?? true }
    public func setAutoScan(_ on: Bool) { try? ledger.set("auto", to: on); wake() }
    public var paused: Bool { ledger.value("paused") ?? false }
    private var cloudConsent: Bool? { ledger.value("cloudConsent") }
    /// 名字不像的那一批另外问；每点一次“全都查一遍”重新问。
    private var wideConsent: Bool? { ledger.value("wideConsent") }
    private var listed: Bool { ledger.value("listed") ?? false }
    private var runNumber: Int { ledger.value("run") ?? 0 }
    private var runEnd: RunEnd? { ledger.value("runEnd") }
    private var runSeen: Bool { ledger.value("runSeen") ?? true }

    // MARK: 用户的动作

    /// 打开、回到前台、网络变了、相册变了，都叫它。该干什么由它自己看。
    public func wake() {
        guard library.access() == .full || library.access() == .limited else { publish(force: true); return }
        if task != nil { again = true; return }
        // 优先级固定：低优先级的线程上，系统相册走另一条后台通道，在模拟器里会一直等不到回应
        task = Task(priority: .userInitiated) { await self.loop() }
    }
    public func pause() async {
        try? ledger.set("paused", to: true)
        await stopTask()
        phase = .paused; publish(force: true)
    }
    public func resume() { try? ledger.set("paused", to: false); resumedAt = nil; asked = true; wake() }
    /// 从 iCloud 接着查。`cellular`：这一次允许用流量。
    /// `wide`：同意的是名字不像三星拍的那一批。
    public func scanCloud(wide: Bool = false, cellular: Bool = false) {
        try? ledger.set(wide ? "wideConsent" : "cloudConsent", to: true); try? ledger.set("paused", to: false)
        cellularAsked = cellular; cloudPass = 0; resumedAt = nil; asked = true; wake()
    }
    public func skipCloudForNow(wide: Bool = false) { try? ledger.set(wide ? "wideConsent" : "cloudConsent", to: false); asked = true; wake() }
    /// 再看一遍有没有新的。查过的不再查。
    public func rescan() {
        try? ledger.set("paused", to: false); try? ledger.set("listed", to: false); try? ledger.set("cursor", nil); try? ledger.retryUnreadable()
        resumedAt = nil; cloudPass = 0; asked = true; wake()
    }

    /// 名字不像三星拍的也都打开看一遍。手机里有原件的直接查，iCloud 里的带着大小重新问。
    public func scanEverything() async {
        await stopTask()
        try? ledger.set("wideConsent", to: Bool?.none); try? ledger.includeOutside()
        rescan()
    }

    /// 转这些；`nil` 是全部找到的。
    public func convert(_ ids: [String]?) async throws {
        await stopTask()
        let list = try ids ?? ledger.found().map(\.id)
        guard !list.isEmpty else { wake(); return }
        let n = runNumber + 1
        try ledger.set("run", to: n); try ledger.set("runEnd", to: RunEnd?.none); try ledger.set("runSeen", to: false)
        try ledger.queue(list, run: n)
        wake(); publish(force: true)
    }
    /// 停下。正在存的那张会存完、核对完。
    public func stopConverting() async {
        dropRest = true; stopping = true
        await task?.value
        stopping = false
        dropQueue(); dropRest = false
        wake(); publish(force: true)
    }
    /// 没轮到的退回“找到了还没转”。断在半路的那张不动，下次先核对它。
    private func dropQueue() {
        guard dropRest, let n = try? ledger.queued(), n > 0 else { return }
        try? ledger.clearQueue(); try? ledger.set("runEnd", to: RunEnd.stopped)
    }
    public func markRunSeen() { try? ledger.set("runSeen", to: true); publish(force: true); wake() }

    /// 停在两张之间。后台时间到了也用它；下次 `wake` 接着来。
    public func halt() async {
        await stopTask()
        // 停的时候又有人叫（切回前台、相册变了）：别丢掉，不然界面写着“正在转”却没人在转
        if again { again = false; wake() }
    }
    private func stopTask() async {
        guard let t = task else { return }
        stopping = true; again = false
        // 正在从 iCloud 取图来查：不等它取完。转到一半的那张不打断，做完再停
        if fetching { t.cancel() }
        await t.value
        stopping = false
    }

    public var isBusy: Bool { task != nil }

    // MARK: 往外报

    public func snapshots() -> AsyncStream<Snapshot> {
        let id = UUID()
        return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { c in
            watchers[id] = c
            c.onTermination = { [weak self] _ in Task { await self?.forget(id) } }
            c.yield(snapshot())
        }
    }
    private func forget(_ id: UUID) { watchers[id] = nil }
    public func refresh() { publish(force: true) }
    private func publish(force: Bool = false) {
        guard !watchers.isEmpty, force || ContinuousClock.now - lastPublished > .milliseconds(120) else { return }
        lastPublished = .now
        let s = snapshot()
        for w in watchers.values { w.yield(s) }
    }
    public func snapshot() -> Snapshot {
        var s = Snapshot()
        s.access = library.access(); s.libraryCount = libraryCount; s.phase = phase; s.resumedAt = resumedAt
        s.network = device.network(); s.freeBytes = device.freeBytes()
        s.lastScan = ledger.value("lastScan"); s.downloaded = ledger.value("downloaded") ?? 0
        s.cloudBytesKnown = ledger.value("cloudBytesKnown") ?? true
        if let c = try? ledger.counts() {
            s.candidates = c.candidates; s.checked = c.candidates - c.waiting - c.cloud - c.wideCloud
            s.found = c.found; s.foundBytes = c.foundBytes; s.firstDate = c.first; s.lastDate = c.last
            s.cloudLeft = c.cloud; s.cloudBytes = c.cloudBytes; s.unreadable = c.unreadable
            s.wideCloud = c.wideCloud; s.wideCloudBytes = c.wideCloudBytes; s.outside = c.outside; s.wide = c.wide; s.otherBrand = c.otherBrand; s.onWide = onWide
            s.failed = c.failed; s.retryable = c.retryable; s.converted = c.done
            s.tray = c.tray; s.trayBytes = c.trayBytes; s.marked = c.marked; s.kept = c.kept; s.mustKeep = c.mustKeep
            if runNumber > 0, let r = try? ledger.runCounts(runNumber) {
                s.run = RunInfo(total: r.total, done: r.done, failed: r.failed, stopped: r.stopped, mustKeep: r.mustKeep, unmatched: r.unmatched,
                                running: c.pending > 0, end: runEnd, seen: runSeen)
            }
        }
        s.samples = (try? ledger.found(limit: 4)) ?? []
        return s
    }

    // MARK: 主循环

    private func loop() async {
        repeat {
            again = false
            await convertAll()
            if !stopping { await scan() }
        } while again && !stopping
        task = nil
        publish(force: true)
    }

    // MARK: 扫描

    private func scan() async {
        cellularNow = cellularAsked; cellularAsked = false; onWide = false
        defer { cellularNow = false }
        if paused { phase = .paused; return }
        let first = fresh; fresh = false
        guard autoScan || asked || ledger.value("lastScan", Date.self) == nil else { await reconcile(); phase = .done; return }
        if first, let c = try? ledger.counts(), case let done = c.candidates - c.waiting - c.cloud - c.wideCloud, done > 0, c.waiting > 0 || c.cloud > 0 && cloudConsent == true || c.wideCloud > 0 && wideConsent == true { resumedAt = done }
        do {
            try await refreshList()
            guard !stopping else { return }
            await reconcile()
            while !stopping, let item = try ledger.waiting(limit: 1).first {
                phase = .local
                try await examine(item, network: false)
                publish()
            }
            guard !stopping else { return }
            for wide in [false, true] where try !ledger.cloudWaiting(pass: -1, wide: wide, limit: 1).isEmpty {
                onWide = wide
                guard let yes = wide ? wideConsent : cloudConsent else { phase = .askCloud; return }
                if yes, try await !scanCloudItems(wide: wide) { return }
            }
            guard !stopping else { return }
            try ledger.set("lastScan", to: Date()); asked = false; resumedAt = nil
            phase = .done
        } catch LibraryError.noSpace {
            phase = .noSpace
        } catch {
            // 停在这里等用户点“接着查”，不假装还在查
            ledger.log("scan stopped: \(error)")
            phase = device.freeBytes() < Self.reserve / 2 ? .noSpace : .paused
        }
    }

    /// 查 iCloud 里的。返回 false：停在半路（等 Wi‑Fi、没网、被叫停）。
    private func scanCloudItems(wide: Bool) async throws -> Bool {
        if cloudPass == 0 { cloudPass = (ledger.value("cloudPass") ?? 0) + 1; try ledger.set("cloudPass", to: cloudPass) }
        while !stopping, let item = try ledger.cloudWaiting(pass: cloudPass, wide: wide, limit: 1).first {
            let net = device.network()
            guard net.online else { phase = .offline; return false }
            guard !net.metered || !wifiOnly || cellularNow else { phase = .waitingWiFi; return false }
            phase = .cloud
            publish()
            do {
                fetching = true; defer { fetching = false }
                try await examine(item, network: true)
            } catch LibraryError.network {
                if stopping { return false }
                guard device.network().online else { phase = .offline; return false }
                try ledger.skipCloud(item.id, pass: cloudPass)
            }
            publish()
        }
        return !stopping
    }

    /// 相册里有哪些图。第一次整个列一遍（断了接着列），以后只看变动。
    private func refreshList() async throws {
        libraryCount = try await library.countImages()
        // 看得见的范围变了不算“相册变动”：只要列的时候或现在是“部分照片”，就整个重列。查过的不会再查
        let access = library.access() == .full ? "full" : "limited"
        if access == "limited" && listed || ledger.value("listedAccess") != access {
            try ledger.set("listed", to: false); try ledger.set("cursor", nil); try ledger.set("listedAccess", to: access)
        }
        if listed, let token = ledger.setting("token") {
            do {
                let c = try await library.changes(since: token)
                for start in stride(from: 0, to: c.touched.count, by: 500) {
                    let part = Array(c.touched[start..<min(start + 500, c.touched.count)])
                    try await add(try await library.images(ids: part))
                }
                if access == "full" { try ledger.recordRemoved(c.deleted) }
                try ledger.set("token", c.token)
                return
            } catch let e as LibraryError where e != .denied {
                // 记号过期，或者是从别的手机的备份里来的：整个重列一遍。查过的不会再查
                ledger.log("list again: \(e)")
                try ledger.set("listed", to: false); try ledger.set("cursor", nil)
            }
        }
        // 先记下现在的位置再列，列的时候进来的新照片下次看变动时不会漏
        if ledger.setting("cursor") == nil { try ledger.set("token", try await library.changeToken()) }
        phase = .listing
        while !stopping {
            let page = try await library.listImages(from: ledger.setting("cursor"), limit: 500)
            try await add(page.assets)
            publish()
            guard let next = page.next else {
                try ledger.set("cursor", nil); try ledger.set("listed", to: true)
                return
            }
            try ledger.set("cursor", next)
        }
    }
    private func add(_ list: [AssetInfo]) async throws {
        let some = list.filter { !$0.isLive && PhotoName.matches($0.filename) }
        guard !some.isEmpty else { return }
        let ours = try ledger.madeByUs(some.map(\.id)), new = some.filter { !ours.contains($0.id) }
        try ledger.addCandidates(new.filter { SamsungName.matches($0.filename) })
        try ledger.addCandidates(new.filter { !SamsungName.matches($0.filename) }, outside: true)
    }

    private func examine(_ item: Item, network: Bool) async throws {
        let file = work.appendingPathComponent("look-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: file) }
        guard device.freeBytes() > Self.reserve / 2 + item.bytes else { throw LibraryError.noSpace }
        do {
            try await library.copyOriginal(item.id, to: file, network: network)
        } catch LibraryError.needsNetwork {
            let known = await library.sizeOfOriginal(item.id)
            if known == nil { try ledger.set("cloudBytesKnown", to: false) }
            // 旧系统不报大小，按像素估
            try ledger.setScan(item.id, .cloud, bytes: known ?? Int64(Double(item.pixels) * 0.35))
            return
        } catch LibraryError.missing {
            try ledger.setScan(item.id, .gone); return
        } catch LibraryError.other(let why) {
            ledger.log("cannot read \(item.id): \(why)")
            try ledger.setScan(item.id, .unreadable); return
        }
        let size = Files.size(file)
        if network { try ledger.set("downloaded", to: (ledger.value("downloaded") ?? Int64(0)) + size) }
        let info = try? Core.inspect(file)
        // 会动的那段是坏的：也算找到，转的时候告诉用户哪张、为什么转不了
        let clipBroken = info?.kind == "damaged" && info?.video != nil
        let state: ScanState = info.map { $0.hasClip || clipBroken ? ($0.isSamsung ? .found : .otherBrand) : $0.kind == "damaged" ? .unreadable : .ordinary } ?? .unreadable
        try ledger.setScan(item.id, state, bytes: size)
    }

    /// 相册在别处被动过：没了的原片划掉；新照片没了的，原片不再提删。
    /// 只在有完全访问时做：权限被收窄时，看不见不等于没了。
    public func reconcile() async {
        guard library.access() == .full, let rows = try? ledger.toReconcile(), !rows.isEmpty else { return }
        for start in stride(from: 0, to: rows.count, by: 500) {
            let part = rows[start..<min(start + 500, rows.count)]
            guard let here = try? await library.existing(part.flatMap { [$0.id] + ($0.newID.map { [$0] } ?? []) }), library.access() == .full else { return }
            let gone = part.filter { !here.contains($0.id) }
            try? ledger.recordDeleted(gone.filter { $0.tray != .none }.map(\.id))
            try? ledger.recordGone(gone.filter { $0.tray == .none }.map(\.id))
            try? ledger.recordLost(part.filter { here.contains($0.id) && $0.tray != .none && $0.newID.map { !here.contains($0) } ?? true }.map(\.id))
        }
    }

    // MARK: 转换

    private func convertAll() async {
        guard (try? ledger.nextToConvert()) != nil else { return }
        var end = RunEnd.finished
        publish(force: true)
        while !stopping, let item = try? ledger.nextToConvert() {
            do {
                if let why = try await convert(item) { try ledger.fail(item.id, why) }
            } catch LibraryError.noSpace {
                try? unqueue(item, .space); end = .noSpace; break
            } catch LibraryError.denied {
                try? ledger.fail(item.id, .refused); end = .denied; break
            } catch {
                // 账本写不进去之类：停下，别空转
                ledger.log("convert stopped: \(error)")
                try? unqueue(item, .refused); end = .stopped; break
            }
            publish()
        }
        // 在循环里就清掉，免得刚停下又被别的动静叫起来接着转
        if stopping && end == .finished { dropQueue(); return }
        try? ledger.clearQueue()
        try? ledger.set("runEnd", to: end)
        publish(force: true)
    }
    /// 断在“已经交给系统”之后的不能退回没转过，否则会再存一张；记成没成，再试时先核对。
    private func unqueue(_ item: Item, _ why: FailReason) throws {
        if try ledger.item(item.id)?.convert == .saving { try ledger.fail(item.id, why) }
    }

    /// 转一张。返回没成的原因；`nil` 是成了。
    private func convert(_ queued: Item) async throws -> FailReason? {
        var item = queued
        if let id = item.newID {
            // 上次断在半路，或核对没过：先看系统里有没有那张
            if try await arrived(id, since: item.savingSince) { return try await check(item) }
            // 只能看到部分照片时，看不见不等于没存进去：不下结论，也不再存一张
            guard library.access() == .full else { return .hidden }
            try ledger.forgetSave(item.id)
            item.newID = nil
        }
        let net = device.network()
        let dir = work.appendingPathComponent("turn-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        // 临时的原图、转出来的一对、相册里的一对，同时在手机上
        guard device.freeBytes() > item.bytes * 3 + Self.reserve / 2 else { throw LibraryError.noSpace }
        let photo = dir.appendingPathComponent("photo"), gone: FailReason = library.access() == .full ? .missing : .hidden
        do {
            try await library.copyOriginal(item.id, to: photo, network: false)
        } catch LibraryError.needsNetwork {
            guard net.online else { return .icloud }
            guard !net.metered || !wifiOnly else { return .wifi }
            do { try await library.copyOriginal(item.id, to: photo, network: true) } catch LibraryError.network { return .icloud } catch LibraryError.missing { return gone }
        } catch LibraryError.missing { return gone } catch LibraryError.network { return .icloud } catch LibraryError.other(let why) { ledger.log("cannot read \(item.id): \(why)"); return .unreadable }

        guard let before = try await library.facts(item.id) else { return gone }
        let made: Core.Conversion
        var still = dir.appendingPathComponent("new.HEIC")
        let video = dir.appendingPathComponent("new.MOV")
        do {
            let info = try Core.inspect(photo)
            guard info.hasClip else { return .damaged }
            guard info.isSamsung else { return .unsupported }
            if info.container == "jpeg" { still = dir.appendingPathComponent("new.JPG") }
            made = try Core.toIphone(photo: photo, still: still, video: video)
        } catch let e as Core.Failure {
            ledger.log("core refused \(item.id): \(e.code) \(e.message)")
            if e.code == "io" {
                if device.freeBytes() < Self.reserve { throw LibraryError.noSpace }
                return .refused
            }
            return e.code == "unsupported" || e.code == "too_large" ? .unsupported : .damaged
        }
        try? FileManager.default.removeItem(at: photo)
        guard let pair = made.content_id, let shape = try? await Files.tracks(video), shape.video > 0, shape.seconds > 0 else { return .damaged }

        var notes = made.dropped + made.hints
        if before.edited { notes.append(.init(code: "edited_here", detail: "", important: true)) }
        let plan = SavePlan(newID: "", contentID: pair, stillHash: try Files.hash(still), videoHash: try Files.hash(video),
                            newBytes: Files.size(still) + Files.size(video), soundTracks: shape.sound,
                            mustKeep: made.keep_original || notes.contains(where: \.important), notes: notes)

        // 账上没有、相册里却已经有一模一样的（比如删过 App 重装）：认下来，不再存
        switch try await alreadySaved(item, plan, in: dir) {
        case .cannotTell(let why): return why
        case .this(let old, let s, let v):
            var p = plan; p.newID = old
            if s != plan.stillHash || v != plan.videoHash {
                // 同一张原片转出来的，但字节不一样（别的版本的程序存的）：认下来，原片留着
                p.stillHash = s; p.videoHash = v; p.mustKeep = true; p.notes.append(.init(code: "not_exact", detail: "", important: true))
            }
            try ledger.beginSaving(item.id, p)
        case .no:
            let name = (item.name as NSString).deletingPathExtension
            let id = item.id
            do {
                try await library.saveLivePhoto(still: still, video: video, name: name, like: id) { [ledger] newID in
                    var p = plan; p.newID = newID
                    try ledger.beginSaving(id, p)
                }
            } catch LibraryError.noSpace { throw LibraryError.noSpace } catch LibraryError.denied { throw LibraryError.denied } catch {
                ledger.log("save refused \(item.id): \(error)")
                return .refused
            }
        }
        guard let saved = try ledger.item(item.id), let id = saved.newID else { return .refused }
        guard try await arrived(id, since: saved.savingSince) else { return .verify }
        return try await check(saved)
    }

    /// 系统可能还在替上一个进程把照片存完，稍等一下再下结论。
    private func arrived(_ id: String, since: Date?) async throws -> Bool {
        if try await library.existing([id]).contains(id) { return true }
        guard let since, abs(since.timeIntervalSinceNow) < 120 else { return false }
        for _ in 0..<10 {
            try? await Task.sleep(for: settle / 10)
            if try await library.existing([id]).contains(id) { return true }
        }
        return false
    }

    private enum Earlier { case no, this(String, still: String, video: String), cannotTell(FailReason) }
    /// 重装、换手机、另一台设备转过：账本是空的，相册里却已经有了。同一时间拍的实况都拿来比。
    /// 原件在 iCloud 的，同名（不看扩展名和大小写）就先下来再比；下不来就说不准，这次不存。
    private func alreadySaved(_ item: Item, _ plan: SavePlan, in dir: URL) async throws -> Earlier {
        let stem = { (n: String) in (n as NSString).deletingPathExtension.lowercased() }
        for one in try await library.livePhotos(takenLike: item.id) where try !ledger.isClaimed(one.id, notBy: item.id) {
            let id = one.id
            let s = dir.appendingPathComponent("old-photo"), v = dir.appendingPathComponent("old-movie")
            defer { try? FileManager.default.removeItem(at: s); try? FileManager.default.removeItem(at: v) }
            let sameName = one.filename.map { $0.isEmpty || stem($0) == stem(item.name) } ?? true
            do {
                do { try await library.copyLivePhoto(id, still: s, video: v, network: false) } catch LibraryError.needsNetwork where sameName {
                    let net = device.network()
                    guard net.online else { return .cannotTell(.icloud) }
                    guard !net.metered || !wifiOnly else { return .cannotTell(.wifi) }
                    try await library.copyLivePhoto(id, still: s, video: v, network: true)
                }
            } catch LibraryError.missing { continue } catch LibraryError.noSpace { throw LibraryError.noSpace } catch {
                if sameName { ledger.log("cannot compare \(id): \(error)"); return .cannotTell(.icloud) }
                continue
            }
            // 配对编号由原片的内容算出：编号一样就是同一张原片转出来的
            let still = try Files.hash(s), video = try Files.hash(v)
            if still == plan.stillHash && video == plan.videoHash { return .this(id, still: still, video: video) }
            if let a = try? Core.inspect(s), let b = try? Core.inspectVideo(v), a.kind != "damaged", a.content_id == plan.contentID, b.content_id == plan.contentID { return .this(id, still: still, video: video) }
        }
        return .no
    }

    /// 从相册里重新取出来核对。过了才记成转好、原片才进待删除。
    private func check(_ item: Item) async throws -> FailReason? {
        switch await NewPhotoCheck.run(item, library: library, work: work, network: canUseNetwork) {
        case .good(let exact):
            let original = try await library.facts(item.id)
            var extra: [Core.Note] = []
            if let original, let id = item.newID {
                var off = try await library.facts(id).map { Self.differences(original, $0) } ?? []
                if !off.isEmpty {
                    if let now = try await library.facts(id), case let what = Self.missing(original, now), !what.isEmpty {
                        do { try await library.fill(what, of: id, from: item.id) } catch { ledger.log("cannot fill in \(id): \(error)") }
                    }
                    off = try await library.facts(id).map { Self.differences(original, $0) } ?? off
                }
                extra += off.map { .init(code: $0, detail: "", important: true) }
            }
            if !exact { extra.append(.init(code: "not_exact", detail: "", important: true)) }
            if original?.edited == true, !item.notes.contains(where: { $0.code == "edited_here" }) { extra.append(.init(code: "edited_here", detail: "", important: true)) }
            try ledger.finish(item.id, extra: extra)
            return nil
        case .unreachable: return .recheck
        case .bad(let why):
            ledger.log("check failed \(item.id) \(item.newID ?? "-"): \(why)")
            return .verify
        }
    }
    private var canUseNetwork: Bool { let n = device.network(); return n.online && (!n.metered || !wifiOnly) }

    /// 原片有、新照片却没有或不一样的。新照片多出来的（用户自己加的收藏、相册）不算。
    static func differences(_ old: AssetFacts, _ new: AssetFacts) -> [String] {
        var out: [String] = []
        if old.taken != nil, new.taken.map({ abs($0.timeIntervalSince(old.taken!)) >= 1 }) ?? true { out.append("detail_time") }
        if let a = old.latitude, let b = old.longitude, new.latitude.map({ abs($0 - a) > 1e-5 }) ?? true || new.longitude.map({ abs($0 - b) > 1e-5 }) ?? true { out.append("detail_place") }
        if old.favorite && !new.favorite { out.append("detail_favorite") }
        if !old.albums.isSubset(of: new.albums) { out.append("detail_album") }
        return out
    }

    /// 新照片缺、可以照原片补上的。时间地点只在新照片完全没有时才补：有、但不一样，可能是用户自己改的，不动它。
    static func missing(_ old: AssetFacts, _ new: AssetFacts) -> Set<Detail> {
        var out = Set<Detail>()
        if old.taken != nil, new.taken == nil { out.insert(.time) }
        if old.latitude != nil, new.latitude == nil { out.insert(.place) }
        if old.favorite, !new.favorite { out.insert(.favorite) }
        if !old.albums.isSubset(of: new.albums) { out.insert(.album) }
        return out
    }

    /// 剩下的地方能转几张（相册里要多一份，另外留出余量）。
    public func fitting(_ ids: [String]?) -> [String] {
        (try? ledger.fitting(ids.map(Set.init), room: device.freeBytes() - Self.reserve)) ?? []
    }
}

/// 新照片还在、还是实况、内容没坏。转完用一次，删原片之前再用一次。
enum NewPhotoCheck {
    enum Answer: Equatable { case good(exact: Bool), unreachable, bad(String) }

    static func run(_ item: Item, library: any PhotoLibrary, work: URL, network: Bool) async -> Answer {
        guard let id = item.newID, id != item.id, let pair = item.contentID else { return .bad("no new photo on record") }
        do {
            guard let f = try await library.facts(id) else { return .bad("not in the library") }
            guard f.isLive, f.hasPhoto, f.hasPairedVideo else { return .bad("not a Live Photo") }
            let dir = work.appendingPathComponent("check-\(UUID().uuidString)")
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: dir) }
            let s = dir.appendingPathComponent("s"), v = dir.appendingPathComponent("v.MOV")
            try await library.copyLivePhoto(id, still: s, video: v, network: network)
            let photo = try Core.inspect(s), movie = try Core.inspectVideo(v)
            guard photo.kind != "damaged", photo.content_id == pair, movie.content_id == pair else { return .bad("pairing identifier") }
            let t = try await Files.tracks(v)
            guard t.video > 0, t.seconds > 0 else { return .bad("no picture track") }
            guard t.sound == item.soundTracks else { return .bad("sound tracks: \(t.sound), expected \(item.soundTracks)") }
            return .good(exact: try Files.hash(s) == item.stillHash && Files.hash(v) == item.videoHash)
        } catch LibraryError.needsNetwork { return .unreachable } catch LibraryError.network { return .unreachable } catch { return .bad("\(error)") }
    }
}
