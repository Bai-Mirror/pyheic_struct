#if DEBUG
import StillMovesEngine
import SwiftUI

/// 只在调试版里：用假数据摆出每一种状态。不碰相册。
/// `SM_STATE=<名字>`：只摆这一种。`SM_SHOTS=1`：每种状态按几种宽度、日夜各画一张，存到 Documents/shots。
struct Gallery: View {
    var state: String
    var look: String?
    @State private var model = AppModel(demo: true)
    static let fromLaunch: Gallery? = {
        let e = ProcessInfo.processInfo.environment
        if e["SM_SHOTS"] != nil { return Gallery(state: "shots") }
        return e["SM_STATE"].map { Gallery(state: $0, look: e["SM_LOOK"]) }
    }()
    var body: some View {
        if state == "shots" { Text(verbatim: "shots").task { await Shots.run() } }
        else { RootView().environment(model).environment(\.demo, true).onAppear { Self.fill(model, state) }.preferredColorScheme(look == "night" ? .dark : look == "day" ? .light : nil) }
    }

    static let states = ["welcome", "perm-denied", "perm-limited", "scan-start", "scan-icloud", "scan-icloud-wide", "scan-running", "scan-paused", "scan-wifi", "scan-resume", "scan-offline", "scan-space",
                         "res-0", "res-0-all", "res-limited", "res-1", "res-many", "res-huge", "res-pick", "storage", "conv", "done-all", "done-unmatched", "done-part", "done-stopped", "done-fail", "idle",
                         "tray", "tray-compare", "tray-marked", "tray-refused", "tray-checking", "tray-waiting", "tray-withheld", "tray-deleted", "tray-kept", "tray-empty", "must-keep",
                         "rev-start", "rev-picked", "rev-done", "rev-saved", "settings", "privacy", "licenses",
                         "store-1", "store-2", "store-3", "store-4", "store-5", "store-6"]

    static func item(_ n: Int, _ name: String = "20210503_184522.jpg", fail: FailReason? = nil, tray: TrayState = .undecided, notes: [Core.Note] = []) -> Item {
        let day = DateComponents(calendar: .current, year: 2024, month: n % 27 < 9 ? 11 : n % 27 < 21 ? 8 : 3, day: 1 + n % 27, hour: 18, minute: 45).date!
        return Item(id: "demo-\(n)", name: name, taken: day, pixels: 12_000_000, bytes: 4_100_000 + Int64(n) * 1000, scan: .found, convert: .done, fail: fail, newID: "new-\(n)", newBytes: 4_300_000, soundTracks: 1, mustKeep: false, notes: notes, tray: tray)
    }
    /// 名字和日期对得上的一串。
    static func storeItem(_ n: Int) -> Item {
        let day = DateComponents(calendar: .current, year: 2019, month: 3, day: 2, hour: 9, minute: 12, second: 41).date!.addingTimeInterval(Double(n) * 576_123)
        let f = DateFormatter(); f.locale = Locale(identifier: "en_US_POSIX"); f.dateFormat = "yyyyMMdd_HHmmss"
        return Item(id: "demo-\(n)", name: f.string(from: day) + ".jpg", taken: day, pixels: 12_000_000, bytes: 4_100_000 + Int64(n == 100 ? 990_000 : n * 7919 % 900_000), scan: .found, convert: .done, newID: "new-\(n)", newBytes: 4_100_000 + Int64(n * 7919 % 900_000), soundTracks: 1, mustKeep: false, notes: [], tray: .undecided)
    }
    static func fill(_ m: AppModel, _ state: String) {
        var s = Snapshot()
        s.access = .full; s.libraryCount = 20412; s.candidates = 1552; s.checked = 486; s.found = 173; s.foundBytes = 1_400_000_000; s.freeBytes = 400_000_000
        s.cloudLeft = 1066; s.cloudBytes = 2_700_000_000; s.downloaded = 500_000_000; s.phase = .cloud; s.lastScan = Date(timeIntervalSinceNow: -7200)
        s.samples = [2, 3, 4, 5].map { item($0) }
        s.firstDate = DateComponents(calendar: .current, year: 2019, month: 3, day: 2).date; s.lastDate = DateComponents(calendar: .current, year: 2024, month: 11, day: 2).date
        let done = { (n: Int) in s.phase = .done; s.checked = 1552; s.found = n; s.cloudLeft = 0 }
        let tray = { (n: Int) in done(0); s.converted = 312; s.tray = n; s.trayBytes = 1_400_000_000; m.trayItems = [7, 12, 21].map { item($0) }; m.path = [.tray] }
        m.limitedAccepted = false; m.storage = nil; m.notice = nil; m.withheld = 0; m.path = []; m.demoItems = []; m.trayItems = []; m.reverse.reset()
        switch state {
        case "welcome": s.access = .unknown
        case "perm-denied": s.access = .none
        case "perm-limited": s.access = .limited; s.libraryCount = 48
        case "scan-start": s.phase = .local; s.checked = 0; s.found = 0
        case "scan-icloud": s.phase = .askCloud; s.checked = 268; s.found = 96; s.cloudLeft = 1284; s.cloudBytes = 3_200_000_000
        case "scan-icloud-wide": s.phase = .askCloud; s.onWide = true; s.candidates = 20100; s.checked = 11800; s.wide = 18548; s.found = 312; s.cloudLeft = 0; s.wideCloud = 8300; s.wideCloudBytes = 24_900_000_000
        case "scan-paused": s.phase = .paused
        case "scan-wifi": s.phase = .waitingWiFi
        case "scan-resume": s.resumedAt = 486
        case "scan-offline": s.phase = .offline
        case "scan-space": s.phase = .noSpace
        case "res-0": done(0); s.outside = 18548
        case "res-0-all": done(0); s.candidates = 20100; s.checked = 20100; s.wide = 18548; s.otherBrand = 12
        case "res-limited": done(1); s.access = .limited; s.libraryCount = 48; m.limitedAccepted = true; s.samples = [item(4, "20231005_142233.jpg")]
        case "res-1": done(1); s.samples = [item(4, "20231005_142233.jpg")]
        case "res-many": done(312); s.unreadable = 2; s.outside = 18548; s.otherBrand = 12
        case "res-huge": done(12847); s.foundBytes = 56_300_000_000
        case "res-pick": done(27); m.demoItems = (0..<27).map { item($0) }; m.path = [.pick]
        case "storage": done(312); m.storage = (1_400_000_000, (0..<88).map(String.init), 312)
        case "conv": done(0); s.run = RunInfo(total: 312, done: 128, running: true)
        case "done-all": done(0); s.tray = 309; s.mustKeep = 3; s.run = RunInfo(total: 312, done: 312, mustKeep: 3, running: false, end: .finished)
        case "done-unmatched": done(0); s.tray = 310; s.mustKeep = 2; s.run = RunInfo(total: 312, done: 312, mustKeep: 2, unmatched: 2, running: false, end: .finished)
        case "done-part": done(0); s.tray = 309; s.failed = 3; s.retryable = 2; s.run = RunInfo(total: 312, done: 309, failed: 3, running: false, end: .finished)
            m.demoItems = [item(1, fail: .icloud), item(2, "20190812_091455(0)_副本_从旧手机导入_最终版_v2.jpg", fail: .damaged), item(3, "20230115_220810.jpg", fail: .refused)]
        case "done-stopped": done(184); s.tray = 128; s.run = RunInfo(total: 312, done: 128, stopped: 184, running: false, end: .stopped)
        case "done-fail": done(0); s.failed = 1; s.retryable = 1; s.run = RunInfo(total: 1, done: 0, failed: 1, running: false, end: .denied); m.demoItems = [item(1, fail: .refused)]
        case "idle": done(0); s.converted = 312; s.outside = 18548; s.unreadable = 2
        case "tray": tray(312); s.mustKeep = 3
        case "tray-compare": tray(312); m.path = [.tray, .compare(start: "demo-12")]
        case "tray-marked": tray(309); s.kept = 3; s.marked = 14
        case "tray-refused": tray(312); m.notice = .denied(312)
        case "tray-checking": tray(312); m.notice = .checking(128, 312)
        case "tray-waiting": tray(312); m.notice = .waiting
        case "tray-withheld": tray(2); m.notice = .deleted(310, 1_390_000_000); m.withheld = 2
        case "tray-deleted": tray(0); m.trayItems = []; m.notice = .deleted(312, 1_400_000_000)
        case "tray-kept": tray(0); m.trayItems = []; m.notice = .kept(312)
        case "tray-empty": tray(0); m.trayItems = []
        case "must-keep": tray(312); s.mustKeep = 3; m.path = [.tray, .mustKeep]
            m.demoItems = [item(1, tray: .mustKeep, notes: [.init(code: "samsung_sound", detail: "", important: true), .init(code: "samsung_depth", detail: "", important: true)]), item(2, tray: .mustKeep, notes: [.init(code: "edited_here", detail: "", important: true)]), item(3, tray: .lost)]
        case "rev-start": m.path = [.reverse]
        case "rev-picked": m.path = [.reverse]; m.reverse.picked = rev.map { .init(name: $0 + ".HEIC", bytes: 3_200_000) }
        case "rev-done", "rev-saved": m.path = [.reverse]; m.reverse.made = rev.map { .init(id: UUID(), file: URL(fileURLWithPath: "/tmp/\($0).heic"), bytes: 5_000_000) }; m.reverse.made[1].says = [Core.Note(code: "android_mark_unusual", detail: "", important: false).text]; m.reverse.finished = true; m.reverse.saved = state == "rev-saved"
        case "settings": m.path = [.settings]
        case "privacy": m.path = [.settings, .privacy]
        case "licenses": m.path = [.settings, .licenses]
        // 商店截图的六屏（release/app-store-截图清单.md），配 scripts/store-shots.sh 用。照片都是程序画的
        case "store-1": done(312); s.samples = (0..<4).map(storeItem)
        case "store-2": done(0); s.run = RunInfo(total: 312, done: 187, running: true)
        case "store-3": tray(312); m.trayItems = (0..<312).map(storeItem); m.path = [.tray, .compare(start: "demo-3")]
        case "store-4": tray(312); m.trayItems = (0..<312).map(storeItem)
        case "store-5": m.path = [.reverse]; m.reverse.picked = (0..<4).map { .init(name: "IMG_48\(21 + $0).HEIC", bytes: 3_200_000 + Int64($0) * 410_000, seed: $0) }
        case "store-6": m.path = [.settings, .privacy]
        default: break
        }
        m.snapshot = s
    }
    private static let rev = ["IMG_4821", "IMG_4822", "IMG_5007", "IMG_E5131_全家福_修过"]
}

@MainActor enum Shots {
    struct Plan { var name: String, size: CGSize, night: Bool, type: UIContentSizeCategory = .large }
    static let plans: [Plan] = [
        .init(name: "402-day", size: .init(width: 402, height: 874), night: false), .init(name: "402-night", size: .init(width: 402, height: 874), night: true),
        .init(name: "320-day", size: .init(width: 320, height: 693), night: false), .init(name: "320-night", size: .init(width: 320, height: 693), night: true),
        .init(name: "1024-day", size: .init(width: 1024, height: 768), night: false), .init(name: "720-night", size: .init(width: 720, height: 900), night: true),
        .init(name: "402-AX5-day", size: .init(width: 402, height: 3600), night: false, type: .accessibilityExtraExtraExtraLarge), .init(name: "320-AX5-night", size: .init(width: 320, height: 4400), night: true, type: .accessibilityExtraExtraExtraLarge)]
    static func run() async {
        UIView.setAnimationsEnabled(false)
        print("plan fonts", UIFont.familyNames.filter { $0.contains("ong") || $0.contains("PingFang") || $0.contains("Serif") }, UIFont.familyNames.count)
        let dir = URL.documentsDirectory.appendingPathComponent("shots")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        guard let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first else { return }
        let only = ProcessInfo.processInfo.environment["SM_ONLY"]?.split(separator: ",").map(String.init), want = ProcessInfo.processInfo.environment["SM_PLAN"]?.split(separator: ",").map(String.init)
        for p in plans where want?.contains(p.name) ?? true {
            for s in Gallery.states where only?.contains(s) ?? true {
                let m = AppModel(demo: true); Gallery.fill(m, s)
                let w = UIWindow(windowScene: scene); w.frame = CGRect(origin: .zero, size: p.size); w.overrideUserInterfaceStyle = p.night ? .dark : .light
                let h = UIHostingController(rootView: RootView().environment(m).environment(Look(fixed: p.night ? "night" : "day")).environment(\.demo, true).environment(\.horizontalSizeClass, p.size.width < 600 ? .compact : .regular))
                h.traitOverrides.preferredContentSizeCategory = p.type
                h.traitOverrides.horizontalSizeClass = p.size.width < 600 ? .compact : .regular
                w.rootViewController = h; w.isHidden = false
                try? await Task.sleep(for: .milliseconds(700))
                let f = UIGraphicsImageRendererFormat(); f.scale = p.size.height > 2000 ? 1 : 2
                let img = UIGraphicsImageRenderer(size: p.size, format: f).image { c in
                    // 太高的窗口系统不给画，直接画图层
                    if p.size.height > 2000 { w.layer.render(in: c.cgContext) } else { w.drawHierarchy(in: w.bounds, afterScreenUpdates: true) }
                }
                try? img.pngData()?.write(to: dir.appendingPathComponent("\(s)-\(p.name).png"))
                w.isHidden = true; w.rootViewController = nil
            }
            print("plan \(p.name) done")
        }
        print("SHOTS DONE"); exit(0)
    }
}
#endif
