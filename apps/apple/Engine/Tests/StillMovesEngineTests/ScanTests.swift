import Foundation
import Testing
@testable import StillMovesEngine

@Suite struct ScanTests {
    @Test func names() {
        for n in ["20230831_174715.heic", "20230831_174715.JPG", "20190812_091455(0)_副本_从旧手机导入_最终版_v2.jpg", "20230831_174715~2.jpeg"] { #expect(SamsungName.matches(n), "\(n)") }
        for n in ["IMG_4821.HEIC", "20230831_174715.mp4", "20231331_174715.jpg", "20230831_1747159.jpg", "20230831-174715.jpg", "", "２０２３０８３１_174715.jpg"] { #expect(!SamsungName.matches(n), "\(n)") }
    }

    @Test func findsOnlyRealOnes() async throws {
        let r = try Rig()
        let yes = [r.add("20230831_174715.heic"), r.add("20210503_184522.jpg"), r.add("20230505_101010.heic")]
        r.add("20230115_220810.jpg"); r.add("IMG_0001.HEIC"); r.add("20220304_030303.heic")
        r.library.add(.init(name: "20200101_000000.HEIC", taken: nil, photo: Data([1]), movie: Data([2])))  // 已经是实况
        let s = await r.scan()
        #expect(s.phase == .done); #expect(s.candidates == 5); #expect(s.checked == 5); #expect(s.unreadable == 1)
        #expect(Set(try r.ledger.found().map(\.id)) == Set(yes))
        #expect(s.foundBytes == yes.reduce(0) { $0 + Int64(r.library.assets[$1]!.photo.count) })
    }

    @Test func eachPhotoOnceAndOnlyChanges() async throws {
        let r = try Rig()
        for i in 0..<30 { r.add("20230115_220810.jpg", name: String(format: "20230115_2208%02d.jpg", i)) }
        _ = await r.scan()
        try r.reopen(); _ = await r.scan()
        await r.engine.rescan(); _ = await r.idle()
        r.library.tokenError = .tokenExpired; _ = await r.scan()
        r.library.tokenError = .other("foreign token"); #expect(await r.scan().phase == .done)
        #expect(r.library.copies.values.allSatisfy { $0 == 1 })
        let new = r.add("20230831_174715.heic")
        let s = await r.scan()
        #expect(s.found == 1); #expect(r.library.copies[new] == 1); #expect(r.library.copies.count == 31)
    }

    @Test func killedMidwayGoesOn() async throws {
        let r = try Rig()
        for i in 0..<40 { r.add(i % 4 == 0 ? "20230831_174715.heic" : "20230115_220810.jpg", name: String(format: "20230115_2208%02d.jpg", i)) }
        let n = Counter()
        r.library.hook = { step, _ in if step == .copy, n.up() == 17 { await never() } }
        await r.engine.wake()
        while n.value < 17 { try await Task.sleep(for: .milliseconds(2)) }
        let before = try r.ledger.counts()
        #expect(before.waiting == 24)
        try r.reopen()
        let s = await r.scan()
        #expect(s.found == 10); #expect(s.checked == 40)
        #expect(r.library.copies.values.allSatisfy { $0 == 1 })
    }

    @Test func pauseStaysPaused() async throws {
        let r = try Rig()
        for i in 0..<20 { r.add("20230115_220810.jpg", name: String(format: "20230115_2208%02d.jpg", i)) }
        let e = r.engine, n = Counter()
        r.library.hook = { step, _ in if step == .copy, n.up() == 5 { Task { await e.pause() }; try await Task.sleep(for: .milliseconds(40)) } }
        await r.engine.wake(); var s = await r.idle()
        try await Task.sleep(for: .milliseconds(60)); s = await r.engine.snapshot()
        #expect(s.phase == .paused); #expect(s.checked < 20)
        try r.reopen(); s = await r.scan()
        #expect(s.phase == .paused)
        await r.engine.resume(); s = await r.idle()
        #expect(s.phase == .done); #expect(s.checked == 20)
    }

    @Test func cloudAsksOnceThenWaitsForWifi() async throws {
        let r = try Rig()
        r.add("20230831_174715.heic"); let c = r.add("20210503_184522.jpg", cloud: true)
        var s = await r.scan()
        #expect(s.phase == .askCloud); #expect(s.found == 1); #expect(s.cloudLeft == 1); #expect(s.cloudBytes == Int64(r.library.assets[c]!.photo.count))
        #expect(r.library.copies[c] == nil)
        r.device.net = .init(online: true, metered: true)
        await r.engine.scanCloud(); s = await r.idle()
        #expect(s.phase == .waitingWiFi); #expect(r.library.copies[c] == nil)
        r.device.net = .init(online: false, metered: false)
        s = await r.scan(); #expect(s.phase == .offline)
        r.device.net = .init(online: true, metered: false)
        s = await r.scan(); #expect(s.phase == .done); #expect(s.found == 2); #expect(s.downloaded > 0)
    }

    @Test func cloudCellularOnceAndLater() async throws {
        let r = try Rig(); r.add("20210503_184522.jpg", cloud: true); r.library.reportsSize = false
        var s = await r.scan(); #expect(s.cloudBytes > 0); #expect(!s.cloudBytesKnown)
        await r.engine.skipCloudForNow(); s = await r.idle()
        #expect(s.phase == .done); #expect(s.cloudLeft == 1)
        r.device.net = .init(online: true, metered: true)
        await r.engine.scanCloud(cellular: true); s = await r.idle(); #expect(s.found == 1)
    }

    @Test func cloudFailureIsNotTheEnd() async throws {
        let r = try Rig(); let bad = r.add("20210503_184522.jpg", cloud: true); r.add("20230831_174715.heic", cloud: true)
        r.library.hook = { step, id in if step == .original, id == bad { throw LibraryError.network } }
        await r.engine.scanCloud(); var s = await r.idle()
        #expect(s.phase == .done); #expect(s.found == 1); #expect(s.cloudLeft == 1)
        r.library.hook = nil
        await r.engine.scanCloud(); s = await r.idle(); #expect(s.found == 2); #expect(s.cloudLeft == 0)
    }

    @Test func shrunkenAccessIsNotDeletion() async throws {
        let r = try Rig(); r.add("20230831_174715.heic"); _ = await r.scan(); _ = try await r.convertAll()
        #expect(await r.engine.snapshot().tray == 1)
        r.library.accessNow = .limited; r.library.visible = []
        _ = await r.scan()
        r.library.accessNow = .full
        #expect(await r.scan().tray == 1)
    }
}

final class Counter: @unchecked Sendable {
    private let lock = NSLock(); private var n = 0
    func up() -> Int { lock.withLock { n += 1; return n } }
    var value: Int { lock.withLock { n } }
}

@Suite struct SettingTests {
    @Test func pausingDoesNotWaitForADownload() async throws {
        let r = try Rig(); r.add("20210503_184522.jpg", cloud: true)
        let started = Counter()
        r.library.hook = { step, _ in if step == .original { _ = started.up(); do { try await Task.sleep(for: .seconds(30)) } catch { throw LibraryError.network } } }
        await r.engine.scanCloud(); while started.value == 0 { try await Task.sleep(for: .milliseconds(2)) }
        let t = ContinuousClock.now; await r.engine.pause()
        #expect(ContinuousClock.now - t < .seconds(5)); #expect(await r.engine.snapshot().phase == .paused); #expect(await r.engine.snapshot().cloudLeft == 1)
        r.library.hook = nil; await r.engine.resume(); #expect(await r.idle().found == 1)
    }
    @Test func unreadableOnceIsNotForever() async throws {
        let r = try Rig(); r.add("20230831_174715.heic"); r.library.hook = { step, _ in if step == .copy { throw LibraryError.other("busy") } }
        #expect(await r.scan().unreadable == 1)
        r.library.hook = nil; await r.engine.rescan(); #expect(await r.idle().found == 1)
        r.library.hook = { step, _ in if step == .copy { throw LibraryError.other("busy") } }
        let s = try await r.convertAll(); #expect(s.failed == 1 && s.retryable == 1)
    }
    @Test func autoOffWaitsForTheUser() async throws {
        let r = try Rig(); r.add("20230115_220810.jpg"); _ = await r.scan()
        await r.engine.setAutoScan(false); _ = await r.idle()
        r.add("20230831_174715.heic"); #expect(await r.scan().found == 0)
        await r.engine.rescan(); #expect(await r.idle().found == 1)
    }
    @Test func saysWhereItStopped() async throws {
        let r = try Rig(); for i in 0..<8 { r.add("20230115_220810.jpg", name: String(format: "20230115_2208%02d.jpg", i)) }
        let n = Counter(); r.library.hook = { step, _ in if step == .copy, n.up() == 5 { await never() } }
        await r.engine.wake(); while n.value < 5 { try await Task.sleep(for: .milliseconds(2)) }
        try r.reopen()
        let seen = Counter(), e = r.engine
        r.library.hook = { step, _ in if step == .copy { Task { if await e.snapshot().resumedAt == 4 { _ = seen.up() } }; try await Task.sleep(for: .milliseconds(10)) } }
        let s = await r.scan(); #expect(seen.value > 0); #expect(s.resumedAt == nil); #expect(s.checked == 8)
    }
}
