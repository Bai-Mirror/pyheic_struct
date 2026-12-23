import BackgroundTasks
import Photos
import StillMovesEngine
import SwiftUI

enum Route: Hashable { case tray, compare(start: String?), mustKeep, pick, reverse, settings, privacy, licenses }

/// 首页那张状态卡现在是哪一种。
enum HomeState: Equatable {
    case welcome, denied, limited
    case scanning, askCloud, paused, waitingWiFi, offline, scanNoSpace
    case none, one, many
    case storage(need: Int64, fits: [String], total: Int)
    case converting, doneAll, donePart, doneFail, idle
}

/// 待删除上面那条提示。
enum TrayNotice: Equatable { case denied(Int), waiting, failed, deleted(Int, Int64), kept(Int), withheld(Int), checking(Int, Int) }

@MainActor @Observable final class AppModel {
    var snapshot = Snapshot()
    var path: [Route] = []
    var limitedAccepted = UserDefaults.standard.bool(forKey: "limitedAccepted")
    var storage: (need: Int64, fits: [String], total: Int)?
    var notice: TrayNotice?
    var withheld = 0
    var trayItems: [Item] = []
    var autoScan = true
    var wifiOnly = true
    let reverse = ReverseModel()

    /// 截图用的假数据里没有引擎。
    @ObservationIgnored private(set) var engine: Engine?
    @ObservationIgnored private var remover: OriginalRemover?
    @ObservationIgnored private var watcher: LibraryWatcher?
    @ObservationIgnored private var hold = UIBackgroundTaskIdentifier.invalid
    /// 账本打不开时说清楚，不假装没事。
    var broken = false

    nonisolated static let lookTask = "com.dmwf994.stillmoves.look"

    init(demo: Bool = false) {
        guard !demo else { return }
        do {
            let home = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true).appendingPathComponent("StillMoves")
            let ledger = try Ledger(file: home.appendingPathComponent("ledger.sqlite"))
            let library = SystemPhotoLibrary(), work = FileManager.default.temporaryDirectory
            let relay = Relay()
            let device = SystemDevice { Task { await relay.engine?.wake() } }
            let e = Engine(library: library, device: device, ledger: ledger, work: work.appendingPathComponent("work"))
            relay.engine = e
            engine = e
            remover = OriginalRemover(library: library, gateway: library, ledger: ledger, work: work.appendingPathComponent("remove"), mayUseNetwork: {
                let n = device.network(), wifi = await e.wifiOnly
                return n.online && (!n.metered || !wifi)
            })
            Task {
                autoScan = await e.autoScan; wifiOnly = await e.wifiOnly
                for await s in await e.snapshots() {
                    let trayChanged = s.tray != snapshot.tray || s.marked != snapshot.marked
                    snapshot = s
                    if trayChanged || trayItems.isEmpty && s.tray > 0 { trayItems = (try? ledger.tray()) ?? [] }
                }
            }
        } catch { broken = true }
        opened()
    }
    private final class Relay: @unchecked Sendable { weak var engine: Engine? }

    // MARK: 首页

    var home: HomeState {
        let s = snapshot
        switch s.access {
        case .unknown: return .welcome
        case .none: return .denied
        case .limited where !limitedAccepted && s.run == nil: return .limited
        default: break
        }
        if let r = s.run {
            if r.running { return .converting }
            if !r.seen, r.total > 0 {
                if r.end == .noSpace, let t = storage { return .storage(need: t.need, fits: t.fits, total: t.total) }
                if r.failed == 0, r.stopped == 0 { return .doneAll }
                return r.done == 0 && r.stopped == 0 ? .doneFail : .donePart
            }
        }
        if let t = storage { return .storage(need: t.need, fits: t.fits, total: t.total) }
        switch s.phase {
        case .idle, .listing, .local, .cloud: return .scanning
        case .askCloud: return .askCloud
        case .paused: return .paused
        case .waitingWiFi: return .waitingWiFi
        case .offline: return .offline
        case .noSpace: return .scanNoSpace
        case .done: break
        }
        if s.found == 0 { return s.converted == 0 && s.failed == 0 ? .none : .idle }
        return s.found == 1 ? .one : .many
    }
    var step: Int {
        switch home {
        case .none, .scanning, .askCloud, .paused, .waitingWiFi, .offline, .scanNoSpace: 1
        case .doneAll: 3
        case .idle: snapshot.tray > 0 ? 3 : 4
        default: 2
        }
    }

    // MARK: 动作

    func acceptLimited() { limitedAccepted = true; UserDefaults.standard.set(true, forKey: "limitedAccepted") }

    /// 打开、回到前台。
    func opened() {
        guard let engine else { return }
        if watcher == nil, PHPhotoLibrary.authorizationStatus(for: .readWrite) != .notDetermined { watcher = LibraryWatcher { Task { await engine.wake() } } }
        Task { await engine.wake() }
    }
    func askAccess() async {
        guard let engine else { return }
        _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        opened(); await engine.refresh()
    }
    private func tell(_ f: @escaping @Sendable (Engine) async -> Void) { guard let engine else { return }; Task { await f(engine) } }
    func pause() { tell { await $0.pause() } }
    func resume() { tell { await $0.resume() } }
    func scanCloud(wide: Bool, cellular: Bool = false) { tell { await $0.scanCloud(wide: wide, cellular: cellular) } }
    func skipCloud(wide: Bool) { tell { await $0.skipCloudForNow(wide: wide) } }
    func scanEverything() { tell { await $0.scanEverything() } }
    func rescan() { tell { await $0.rescan() } }
    func stop() { tell { await $0.stopConverting() } }
    func leaveResult() { storage = nil; tell { await $0.markRunSeen() } }
    func setAuto(_ on: Bool) { autoScan = on; tell { await $0.setAutoScan(on) } }
    func setWifiOnly(_ on: Bool) { wifiOnly = on; tell { await $0.setWifiOnly(on) } }

    /// 转这些（`nil`：全部）。放不下就先说放得下几张。
    func convert(_ ids: [String]? = nil) {
        guard let engine else { return }
        Task {
            let want = ids ?? ((try? engine.ledger.found().map(\.id)) ?? []), fits = await engine.fitting(want)
            path.removeAll()
            if fits.count < want.count {
                let bytes = ((try? engine.ledger.found()) ?? []).filter { Set(want).contains($0.id) }.reduce(0) { $0 + $1.bytes }
                storage = (bytes, fits, want.count)
            } else { await start(want) }
        }
    }
    func convertFitting() { if let f = storage?.fits, !f.isEmpty { storage = nil; Task { await start(f) } } }
    private func start(_ ids: [String]) async {
        guard let engine else { return }
        storage = nil
        try? await engine.convert(ids)
    }
    /// 没成的再试。空间的事在引擎里逐张看。
    func retry(_ ids: [String]? = nil) {
        guard let engine else { return }
        Task { await start(ids ?? ((try? engine.ledger.failed().filter { ![.damaged, .unsupported, .missing].contains($0.fail) }.map(\.id)) ?? [])) }
    }
    func failures() -> [Item] { (try? engine?.ledger.failed()) ?? demoItems }
    func found() -> [Item] { (try? engine?.ledger.found()) ?? demoItems }
    func mustKeep() -> [Item] { (try? engine?.ledger.mustKeep()) ?? demoItems }
    var demoItems: [Item] = []

    // MARK: 待删除

    func refreshTray() { if let l = engine?.ledger { trayItems = (try? l.tray()) ?? [] } }
    /// 只是记下，不删。
    func decide(_ id: String, _ state: TrayState) {
        guard let engine else { return }
        guard !locked else { return }
        // 赶不上的（已经交给系统）不假装记下了
        if let late = try? engine.ledger.setTray([id], state), !late.isEmpty { notice = .waiting }
        refreshTray()
        Task { await engine.refresh() }
    }
    func keepRest() {
        guard let engine else { return }
        let ids = trayItems.map(\.id)
        let late = (try? engine.ledger.setTray(ids, .kept)) ?? ids; refreshTray(); notice = late.isEmpty ? .kept(ids.count) : .waiting; withheld = 0
        Task { await engine.refresh() }
    }
    var removing: Bool { if case .checking = notice { true } else { false } }
    /// 核对期间、确认框还没有结果时，名单不许改。
    var locked: Bool { removing || notice == .waiting }
    /// 用户点了“删掉”。这是整个 App 里唯一会走到系统删除的地方。
    func remove(markedOnly: Bool) {
        guard let remover, let engine, !removing else { return }
        let list = trayItems.filter { !markedOnly || $0.tray == .marked }, bytes = Dictionary(uniqueKeysWithValues: list.map { ($0.id, $0.bytes) })
        notice = .checking(0, list.count); withheld = 0
        Task {
            let r = await remover.remove(list.map(\.id)) { n, all in
                Task { @MainActor in if self.removing { self.notice = .checking(n, all) } }
            } settled: { late in Task { @MainActor in self.show(late, bytes: bytes); await engine.refresh() } }
            show(r, bytes: bytes)
            await engine.reconcile(); await engine.refresh()
        }
    }
    private func show(_ r: RemovalReport, bytes: [String: Int64]) {
        withheld = r.withheld.count
        switch r.outcome {
        case .finished: notice = r.deleted.isEmpty ? .failed : .deleted(r.deleted.count, r.deleted.reduce(0) { $0 + (bytes[$1] ?? 0) })
        case .denied: notice = .denied(r.asked)
        case .waiting: notice = .waiting
        case .failed: notice = .failed
        case .nothing: notice = r.withheld.isEmpty ? nil : .withheld(r.withheld.count)
        }
        refreshTray()
    }

    // MARK: 后台

    /// 退到后台：手上这张做完；没做完的请系统之后找时间接着来。
    func wentToBackground() {
        guard let engine else { return }
        let app = UIApplication.shared
        hold = app.beginBackgroundTask { Task { @MainActor in await engine.halt(); self.endHold() } }
        Task {
            while await engine.isBusy, hold != .invalid { try? await Task.sleep(for: .milliseconds(300)) }
            endHold()
        }
        Task { await Self.schedule(engine) }
    }
    private func endHold() { if hold != .invalid { UIApplication.shared.endBackgroundTask(hold); hold = .invalid } }

    private static func schedule(_ engine: Engine) async {
        let s = await engine.snapshot()
        guard s.access == .full || s.access == .limited else { return }
        let pending = s.run?.running == true || s.phase.isWorking || s.phase == .waitingWiFi || s.phase == .offline
        guard await engine.autoScan || pending else { return }
        let r = BGProcessingTaskRequest(identifier: lookTask)
        r.requiresNetworkConnectivity = s.phase == .cloud || s.phase == .waitingWiFi || s.phase == .offline
        r.requiresExternalPower = false
        // 有没做完的就尽早，否则隔几个小时看一眼；到底什么时候跑由系统定
        r.earliestBeginDate = pending ? nil : Date(timeIntervalSinceNow: 4 * 3600)
        try? BGTaskScheduler.shared.submit(r)
    }
    func runInBackground(_ task: BGTask) {
        guard let engine else { task.setTaskCompleted(success: false); return }
        let over = Flag()
        task.expirationHandler = { over.set(); Task { await engine.halt() } }
        let done = Handoff(task)
        Task {
            await engine.wake()
            while await engine.isBusy, !over.isSet { try? await Task.sleep(for: .milliseconds(300)) }
            await Self.schedule(engine)
            done.task.setTaskCompleted(success: true)
        }
    }
    private final class Flag: @unchecked Sendable { private let lock = NSLock(); private var on = false; func set() { lock.withLock { on = true } }; var isSet: Bool { lock.withLock { on } } }
    private struct Handoff: @unchecked Sendable { let task: BGTask; init(_ t: BGTask) { task = t } }
}

/// 相册有变动就叫一声；一连串变动只叫一次。
final class LibraryWatcher: NSObject, PHPhotoLibraryChangeObserver, @unchecked Sendable {
    private let lock = NSLock(), call: @Sendable () -> Void
    private var waiting = false
    init(_ f: @escaping @Sendable () -> Void) { call = f; super.init(); PHPhotoLibrary.shared().register(self) }
    deinit { PHPhotoLibrary.shared().unregisterChangeObserver(self) }
    func photoLibraryDidChange(_ change: PHChange) {
        guard lock.withLock({ if waiting { return false }; waiting = true; return true }) else { return }
        DispatchQueue.global().asyncAfter(deadline: .now() + 1.5) { [weak self] in guard let self else { return }; self.lock.withLock { self.waiting = false }; self.call() }
    }
}
