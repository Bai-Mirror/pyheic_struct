import Foundation
import Testing
@testable import StillMovesEngine

@Suite struct ConvertTests {
    static let good = ["20230831_174715.heic", "20230901_080102.heic", "20210503_184522.jpg", "20190812_091455.jpg", "20220214_120000.heic"]

    @Test func convertsAndChecks() async throws {
        let r = try Rig(); let ids = Self.good.map { r.add($0) }
        let sound = r.add("20230505_101010.heic"), soundJpg = r.add("20230506_101010.jpg"), broken = r.add("20220303_030303.jpg"), edited = r.add("20230831_174715.heic", name: "20230831_174716.heic", edited: true)
        _ = await r.scan(); let s = try await r.convertAll()
        #expect(s.run == RunInfo(total: 9, done: 8, failed: 1, mustKeep: 3, running: false, end: .finished))
        #expect(r.library.live.count == 8)
        #expect(Set(try r.ledger.tray().map(\.id)) == Set(ids))
        let keep = try r.ledger.mustKeep()
        #expect(Set(keep.map(\.id)) == [sound, soundJpg, edited])
        #expect(keep.first { $0.id == sound }!.notes.filter(\.important).map(\.code) == ["samsung_sound", "samsung_depth"])
        #expect(keep.first { $0.id == edited }!.notes.contains { $0.code == "edited_here" })
        #expect(try r.ledger.failed().map { [$0.id, $0.fail!.rawValue] } == [[broken, "damaged"]])
        for i in ids { #expect(r.library.assets[i] != nil) }
        // 没有声音的那张也认得出“本来就没有”
        #expect(try r.ledger.tray().map(\.soundTracks).sorted() == [0, 1, 1, 1, 1])
    }

    /// 在每一次和相册打交道的地方各杀一次，重新打开跑完：一张不多、一张不少、原片都在。
    @Test(arguments: [false, true]) func killedAtEveryStep(late: Bool) async throws {
        let names = ["20230831_174715.heic", "20210503_184522.jpg", "20230505_101010.heic"]
        var step = 1, finished = false
        while !finished {
            let r = try Rig(); let ids = names.map { r.add($0) }
            _ = await r.scan()
            let n = Counter(), stop = step, hit = Counter()
            r.library.lateCommit = late
            r.library.hook = { _, _ in if n.up() == stop { _ = hit.up(); await never() } }
            try await r.engine.convert(nil)
            while hit.value == 0, await r.engine.isBusy { try await Task.sleep(for: .milliseconds(3)) }
            finished = hit.value == 0
            try r.reopen(); r.library.lateCommit = false
            let s = await r.scan()
            #expect(r.library.live.count == 3, "killed at \(stop)")
            #expect(s.run?.done == 3 && s.run?.running == false, "killed at \(stop)")
            #expect(s.tray == 2 && s.mustKeep == 1, "killed at \(stop)")
            #expect(ids.allSatisfy { r.library.assets[$0] != nil })
            let new = try ids.map { try r.ledger.item($0)!.newID! }
            #expect(Set(new) == Set(r.library.live), "killed at \(stop)")
            step += 1
        }
        #expect(step > 15)
        print("killed at \(step - 2) different steps, late commit: \(late)")
    }

    @Test func reinstalledDoesNotDuplicate() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }
        r.add(Self.good[0], name: "20230831_174715(0).heic")   // 同一张有两份：各转各的
        _ = await r.scan(); _ = try await r.convertAll(); #expect(r.library.live.count == 6)
        let fresh = try Ledger(file: r.home.appendingPathComponent("fresh.sqlite"))
        r.ledger = fresh; r.engine = Engine(library: r.library, device: r.device, ledger: fresh, work: r.home.appendingPathComponent("f"))
        _ = await r.scan(); let s = try await r.convertAll()
        #expect(r.library.live.count == 6); #expect(s.tray == 6)
        #expect(Set(try r.ledger.tray().compactMap(\.newID)).count == 6)
    }

    @Test func lostSoundIsCaught() async throws {
        let r = try Rig(); r.add(Self.good[0]); _ = await r.scan()
        let silent = Self.good[4], donor = try Self.pair(silent), was = try Self.pair(Self.good[0])
        // 系统那边把视频换成没有声音的；编号改成一样，只有声音不对
        r.library.spoil = { photo, _ in (photo, Self.renamed(donor.1, donor.2, was.2)) }
        let s = try await r.convertAll()
        #expect(s.failed == 1); #expect(s.tray == 0); #expect(try r.ledger.failed().first?.fail == .verify)
        #expect(r.library.live.count == 1)
        // 再试：先核对那张已经存进去的，不再存第二张
        r.library.spoil = nil
        _ = try await r.engine.convert(try r.ledger.failed().map(\.id)); _ = await r.idle()
        #expect(r.library.live.count == 1); #expect(try r.ledger.failed().count == 1)
        // 坏的那张被用户删了：这才重新存
        r.library.drop(r.library.live)
        _ = try await r.engine.convert(try r.ledger.failed().map(\.id)); let e = await r.idle()
        #expect(e.tray == 1); #expect(r.library.live.count == 1)
    }
    static func pair(_ f: String) throws -> (Data, Data, String) {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString); try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: d) }
        let c = try Core.toIphone(photo: Rig.fixtures.appendingPathComponent(f), still: d.appendingPathComponent("s"), video: d.appendingPathComponent("v"))
        return (try Data(contentsOf: d.appendingPathComponent("s")), try Data(contentsOf: d.appendingPathComponent("v")), c.content_id!)
    }
    static func renamed(_ d: Data, _ a: String, _ b: String) -> Data { var d = d; while let r = d.range(of: Data(a.utf8)) { d.replaceSubrange(r, with: Data(b.utf8)) }; return d }

    @Test func missingMovieAndWrongPairAreCaught() async throws {
        for kind in 0..<2 {
            let r = try Rig(); r.add(Self.good[0]); _ = await r.scan()
            r.library.spoil = { p, m in kind == 0 ? (p, nil) : (p, Self.renamed(m, try! Self.pair(Self.good[0]).2, "11111111-2222-3333-4444-555555555555")) }
            let s = try await r.convertAll()
            #expect(s.failed == 1 && s.tray == 0, "\(kind)")
        }
    }
    @Test func alteredBytesKeepTheOriginal() async throws {
        let r = try Rig(); r.add(Self.good[0]); _ = await r.scan()
        r.library.spoil = { p, m in (p, m + Data([0, 0, 0, 8] + Array("free".utf8))) }
        let s = try await r.convertAll()
        #expect(s.tray == 0 && s.mustKeep == 1 && s.failed == 0)
        #expect(try r.ledger.mustKeep().first!.notes.contains { $0.code == "not_exact" })
    }

    @Test func spaceRunsOut() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }; _ = await r.scan()
        let n = Counter(), d = r.device
        r.library.hook = { step, _ in if step == .saved, n.up() == 2 { d.free = 1 << 20 } }
        var s = try await r.convertAll()
        #expect(s.run?.end == .noSpace); #expect(s.run?.done == 2); #expect(s.found == 3); #expect(s.failed == 0)
        #expect(await r.engine.fitting(nil).isEmpty)
        r.library.hook = nil; r.device.free = 50 << 30
        s = try await r.convertAll(); #expect(s.tray == 5); #expect(r.library.live.count == 5)
    }
    /// 系统说放不下，发生在记账以后。
    @Test func systemRefusesForSpace() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }; _ = await r.scan()
        r.library.hook = { step, _ in if step == .commit { throw LibraryError.noSpace } }
        var s = try await r.convertAll()
        #expect(s.run?.end == .noSpace); #expect(r.library.live.isEmpty); #expect(s.tray == 0)
        r.library.hook = nil
        try await r.engine.convert(try (r.ledger.failed() + r.ledger.found()).map(\.id)); s = await r.idle()
        #expect(s.tray == 5); #expect(r.library.live.count == 5)
    }
    @Test func systemRefusesToSave() async throws {
        let r = try Rig(); r.add(Self.good[0]); _ = await r.scan()
        r.library.hook = { step, _ in if step == .save { throw LibraryError.other("system said no") } }
        let s = try await r.convertAll()
        #expect(s.failed == 1); #expect(try r.ledger.failed().first?.fail == .refused); #expect(r.library.live.isEmpty)
    }
    @Test func accessTakenAway() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }; _ = await r.scan()
        r.library.hook = { step, _ in if step == .save { throw LibraryError.denied } }
        let s = try await r.convertAll()
        #expect(s.run?.end == .denied); #expect(s.run?.failed == 1); #expect(s.found == 4)
    }
    @Test func cloudOriginalWhenConverting() async throws {
        let r = try Rig(); let id = r.add(Self.good[0]); _ = await r.scan()
        r.library.assets[id]!.cloud = true   // 查完以后系统把原图腾掉了
        r.device.net = .init(online: false, metered: false)
        _ = try await r.convertAll(); #expect(try r.ledger.failed().first?.fail == .icloud)
        r.device.net = .init(online: true, metered: true)
        try await r.engine.convert([id]); _ = await r.idle(); #expect(try r.ledger.failed().first?.fail == .wifi)
        r.device.net = .init(online: true, metered: false)
        r.library.hook = { step, _ in if step == .original { throw LibraryError.network } }
        try await r.engine.convert([id]); _ = await r.idle(); #expect(try r.ledger.failed().first?.fail == .icloud)
        r.library.hook = nil
        try await r.engine.convert([id]); #expect(await r.idle().tray == 1)
    }
    @Test func stopKeepsWhatIsDone() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }; _ = await r.scan()
        let n = Counter(), e = r.engine
        r.library.hook = { step, _ in if step == .saved, n.up() == 2 { Task { await e.stopConverting() }; try await Task.sleep(for: .milliseconds(50)) } }
        try await r.engine.convert(nil); _ = await r.idle(); try await Task.sleep(for: .milliseconds(80))
        let s = await r.idle()
        #expect(s.run?.end == .stopped); #expect(s.run?.done == 2); #expect(s.run?.stopped == 3); #expect(s.found == 3); #expect(r.library.live.count == 2)
    }
    @Test func pickedOnly() async throws {
        let r = try Rig(); let ids = Self.good.map { r.add($0) }; _ = await r.scan()
        try await r.engine.convert([ids[1], ids[3], "nonsense"]); let s = await r.idle()
        #expect(s.run?.total == 2); #expect(s.found == 3); #expect(r.library.live.count == 2)
    }
    @Test func comparison() async throws {
        let r = try Rig(); r.add(Self.good[0]); r.add(Self.good[2]); _ = await r.scan(); _ = try await r.convertAll()
        for i in try r.ledger.tray() { let c = try #require(await r.engine.compare(i)); #expect(c.samePicture && c.sameTime && c.samePlace); #expect(c.newBytes == i.newBytes) }
    }
    @Test func backToSamsung() throws {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString); defer { try? FileManager.default.removeItem(at: d) }
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        let s = d.appendingPathComponent("s"), v = d.appendingPathComponent("v"), p = try Self.pair(Self.good[0]); try p.0.write(to: s); try p.1.write(to: v)
        let a = try ToSamsung.make(still: s, video: v, name: "IMG_1.HEIC", folder: d.appendingPathComponent("o")), b = try ToSamsung.make(still: s, video: v, name: "IMG_1.HEIC", folder: d.appendingPathComponent("o"))
        #expect(a.file.lastPathComponent == "IMG_1.heic"); #expect(b.file.lastPathComponent == "IMG_1 2.heic")
        #expect(try Core.inspect(a.file).kind == "samsung_heic")
        try Self.renamed(p.1, p.2, "11111111-2222-3333-4444-555555555555").write(to: v)
        #expect(try Core.inspect(ToSamsung.make(still: s, video: v, name: "x", folder: d.appendingPathComponent("o")).file).hasClip)
    }
}
