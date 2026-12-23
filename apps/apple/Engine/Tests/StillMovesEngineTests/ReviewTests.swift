import Foundation
import Testing
@testable import StillMovesEngine

/// 2026-12-22 独立复核提的每一条，各有一个回归测试。
@Suite struct ReviewTests {
    static let good = ConvertTests.good
    func ready() async throws -> (Rig, [String]) {
        let r = try Rig(); let ids = Self.good.map { r.add($0) }
        _ = await r.scan(); _ = try await r.convertAll()
        r.library.deleteAnswer = { [l = r.library] in l.drop($0); return .finished }
        return (r, ids)
    }

    // MARK: 1 点了“留着”仍被删

    /// 从点“删掉”到确认框弹出再到删完，在每一次和相册打交道的地方各插一次“留着”。
    @Test func keepAtEveryMoment() async throws {
        var step = 1, reached = true, early = 0, late = 0
        while reached {
            let (r, ids) = try await ready(), n = Counter(), hit = Counter(), refused = Counter(), stop = step, l = r.ledger, pick = ids[step % ids.count]
            r.library.hook = { _, _ in if n.up() == stop { _ = hit.up(); if !(try l.setTray([pick], .kept)).isEmpty { _ = refused.up() } } }
            let x = await r.remover().remove(ids)
            reached = hit.value > 0
            guard reached else { break }
            if refused.value == 0 {
                early += 1
                #expect(r.library.assets[pick] != nil, "kept at \(stop) but deleted"); #expect(r.library.prompts.allSatisfy { !$0.contains(pick) }, "kept at \(stop) but asked")
                #expect(x.deleted.count == 4 && x.asked == 4); #expect(try r.ledger.item(pick)?.tray == .kept)
            } else {
                late += 1   // 确认框已经弹出：明说来不及，账本也不写“留着”
                #expect(r.library.prompts.first?.contains(pick) == true); #expect(try r.ledger.item(pick)?.tray == .deleted)
            }
            step += 1
        }
        print("keep inserted at \(step - 1) moments: \(early) in time, \(late) told it was too late")
        #expect(early > 15 && late >= 1)
    }
    /// 另一个线程在随机时刻点“留着”：要么没删，要么明说来不及，没有第三种。
    @Test func keepFromAnotherThread() async throws {
        var early = 0, late = 0
        for k in 0..<40 {
            let (r, ids) = try await ready(), l = r.ledger, m = r.remover()
            async let x = m.remove(ids)
            var told = Set<String>()
            for id in ids { try await Task.sleep(for: .microseconds(Int.random(in: 0...(k % 2 == 0 ? 30_000 : 6_000)))); told.formUnion(try l.setTray([id], .kept)) }
            _ = await x
            for id in ids where !told.contains(id) { guard try l.item(id)?.tray == .kept else { continue }; early += 1; #expect(r.library.assets[id] != nil); #expect(!r.library.prompts.joined().contains(id)) }
            for id in told { late += 1; #expect(r.library.assets[id] == nil) }
            #expect(ids.allSatisfy { r.library.assets[$0] != nil || r.library.prompts.joined().contains($0) })
        }
        print("random keeps: \(early) in time, \(late) too late")
    }
    @Test func unmarkedOrAllKeptMeansNoDialog() async throws {
        let (r, ids) = try await ready(), l = r.ledger
        try l.setTray([ids[0]], .marked)
        r.library.hook = { s, _ in if s == .deleteAsked { try l.setTray([ids[0]], .undecided) } }
        var x = await r.remover().remove([ids[0]]); #expect(x.outcome == .nothing); #expect(r.library.prompts.isEmpty)
        r.library.hook = { s, _ in if s == .deleteAsked { try l.setTray(ids, .kept) } }
        x = await r.remover().remove(ids); #expect(x.outcome == .nothing); #expect(r.library.prompts.isEmpty); #expect(ids.allSatisfy { r.library.assets[$0] != nil })
    }
    /// 点了“不允许”以后，名单解开，又能改了。
    @Test func canKeepAgainAfterDenial() async throws {
        let (r, ids) = try await ready(); r.library.deleteAnswer = { _ in .denied }
        _ = await r.remover().remove(ids)
        #expect(try r.ledger.setTray(ids, .kept).isEmpty); #expect(try r.ledger.tray().isEmpty)
    }

    // MARK: 第二次复核 1：核对过以后、弹框以前又变了

    @Test(arguments: ["newGone", "newNotLive", "newEdited", "originalEdited"]) func changedAfterItsCheck(_ what: String) async throws {
        var step = 1, stopped = 0, after = 0
        while true {
            let (r, ids) = try await ready(), n = Counter(), hit = Counter(), up = Counter(), stop = step, l = r.library, pick = ids[step % ids.count], new = try r.ledger.item(pick)!.newID!
            l.hook = { s, _ in
                if s == .dialogUp { _ = up.up() }
                guard n.up() == stop else { return }
                _ = hit.up(); if up.value > 0 { _ = up.up() }
                switch what { case "newGone": l.drop([new]); case "newNotLive": l.assets[new]?.movie = nil; case "newEdited": l.assets[new]?.edited = true; default: l.assets[pick]?.edited = true }
            }
            let x = await r.remover().remove(ids)
            guard hit.value > 0 else { break }
            if up.value >= 2 { after += 1 } else {   // 框还没弹出来：原片一定还在，并且说明了
                stopped += l.assets[pick] != nil ? 1 : 0
                #expect(l.assets[pick] != nil, "\(what) at \(stop)"); #expect(!l.prompts.joined().contains(pick)); #expect(x.withheld[pick] != nil, "\(what) at \(stop)")
                #expect(x.asked == 4 && x.deleted.count == 4)
            }
            step += 1
        }
        print("\(what): different moments \(step - 1), stopped \(stopped), after the dialog \(after)"); #expect(stopped > 15)
    }
    @Test func nothingLeftMeansNoDialog() async throws {
        let (r, ids) = try await ready(), l = r.library; l.hook = { s, _ in if s == .deleteAsked { l.drop(l.live) } }
        let x = await r.remover().remove(ids); #expect(x.outcome == .nothing); #expect(x.withheld.count == 5); #expect(l.prompts.isEmpty); #expect(ids.allSatisfy { l.assets[$0] != nil })
    }

    // MARK: 第二次复核 2：用户自己改过的不覆盖

    @Test func whatTheUserChangedStays() async throws {
        let r = try Rig(); let id = r.add(Self.good[0]); r.library.assets[id]!.favorite = true
        _ = await r.scan(); _ = try await r.convertAll(); let new = r.library.live[0]
        // 原片没有地点，用户给新照片加了一个；收藏没了
        r.library.assets[new]!.place = 0.7; r.library.assets[new]!.favorite = false
        try fresh(r); _ = await r.scan(); var s = try await r.convertAll()
        #expect(r.library.assets[new]!.place == 0.7); #expect(r.library.assets[new]!.favorite); #expect(s.tray == 1)
        // 两边都有、不一样：不动，照实说，原片留着
        r.library.assets[id]!.place = 0.5; try fresh(r); _ = await r.scan(); s = try await r.convertAll()
        #expect(r.library.assets[new]!.place == 0.7); #expect(s.tray == 0 && s.mustKeep == 1); #expect(try r.ledger.item(id)!.notes.contains { $0.code == "detail_place" })
        #expect(r.library.live.count == 1)
    }
    @Test func timeIsNeverOverwritten() {
        let a = AssetFacts(isLive: false, hasPairedVideo: false, taken: Date(timeIntervalSince1970: 100), latitude: 1, longitude: 1), b = AssetFacts(isLive: true, hasPairedVideo: true, taken: Date(timeIntervalSince1970: 999), latitude: 2, longitude: 2)
        #expect(Engine.missing(a, b).isEmpty); #expect(Engine.differences(a, b) == ["detail_time", "detail_place"])
        #expect(Engine.missing(a, AssetFacts(isLive: true, hasPairedVideo: true)) == [.time, .place])
    }

    // MARK: 第二次复核 3：存好了、只是没取回来核对

    @Test func savedButNotCheckedSaysSo() async throws {
        let r = try Rig(); let id = r.add(Self.good[0]); _ = await r.scan(); r.library.hook = { s, _ in if s == .check { throw LibraryError.network } }
        let s = try await r.convertAll(); #expect(r.library.live.count == 1); #expect(try r.ledger.item(id)?.fail == .recheck); #expect(s.retryable == 1)
        r.library.hook = nil; try await r.engine.convert([id]); #expect(await r.idle().tray == 1); #expect(r.library.live.count == 1)
    }

    // MARK: 2 权限变宽、变窄

    @Test func widerAccessListsAgain() async throws {
        let r = try Rig(); let ids = Self.good.map { r.add($0) }
        r.library.visible = [ids[0]]; r.library.accessNow = .limited
        var s = await r.scan(); #expect(s.found == 1); #expect(s.libraryCount == 1)
        r.library.visible = [ids[0], ids[1]]                       // “再多选几张”
        s = await r.scan(); #expect(s.found == 2)
        try r.reopen(); r.library.accessNow = .full               // 去设置里改成所有照片，系统会重开 App
        s = await r.scan(); #expect(s.found == 5); #expect(s.phase == .done)
        #expect(r.library.copies.values.allSatisfy { $0 == 1 })
    }
    @Test func narrowerAccessThenRetryStoresNothingTwice() async throws {
        let r = try Rig(); let id = r.add(Self.good[0]); _ = await r.scan()
        r.library.hook = { s, _ in if s == .check { throw LibraryError.network } }
        _ = try await r.convertAll(); r.library.hook = nil
        #expect(r.library.live.count == 1); #expect(try r.ledger.failed().count == 1)
        r.library.visible = [id]; r.library.accessNow = .limited; try r.reopen(); _ = await r.scan()
        try await r.engine.convert([id]); _ = await r.idle()
        #expect(r.library.live.count == 1); #expect(try r.ledger.item(id)?.fail == .hidden)
        try r.reopen(); r.library.accessNow = .full; _ = await r.scan()
        try await r.engine.convert([id]); let s = await r.idle(); #expect(r.library.live.count == 1); #expect(s.tray == 1)
    }
    @Test func narrowedThenWidenedComesBack() async throws {
        let r = try Rig(); let ids = Self.good.map { r.add($0) }; _ = await r.scan()
        r.library.visible = [ids[0]]; r.library.accessNow = .limited; _ = await r.scan()
        let s = try await r.convertAll(); #expect(s.tray == 1); #expect(try r.ledger.failed().allSatisfy { $0.fail == .hidden })
        let x = await r.remover().remove(ids); #expect(x.deleted.isEmpty || x.deleted == [ids[0]])
        r.library.accessNow = .full; _ = await r.scan()
        try await r.engine.convert(try r.ledger.failed().map(\.id)); #expect(await r.idle().failed == 0); #expect(r.library.live.count == 5)
    }

    // MARK: 3 重装、换手机、两台设备

    func fresh(_ r: Rig) throws { r.ledger = try Ledger(file: r.home.appendingPathComponent("\(UUID().uuidString).sqlite")); r.engine = Engine(library: r.library, device: r.device, ledger: r.ledger, work: r.home.appendingPathComponent("w-\(UUID().uuidString)"), settle: .milliseconds(200)) }

    @Test func newPhonesDoNotStoreAgain() async throws {
        let (r, _) = try await ready(); for k in r.library.live { r.library.assets[k]!.cloud = true; r.library.assets[k]!.name = r.library.assets[k]!.name.lowercased() }
        for (net, why) in [(NetworkState(online: false, metered: false), FailReason.icloud), (.init(online: true, metered: true), .wifi)] {
            try fresh(r); r.device.net = net; _ = await r.scan(); let s = try await r.convertAll()
            #expect(s.failed == 5 && s.tray == 0); #expect(try r.ledger.failed().allSatisfy { $0.fail == why }); #expect(r.library.live.count == 5)
        }
        r.device.net = .init(online: true, metered: false)
        try await r.engine.convert(try r.ledger.failed().map(\.id)); let s = await r.idle()
        #expect(r.library.live.count == 5); #expect(s.tray == 5)
    }
    @Test func brokenDownloadIsNotTakenAsNew() async throws {
        let (r, _) = try await ready(); for k in r.library.live { r.library.assets[k]!.cloud = true }
        try fresh(r); _ = await r.scan(); r.library.hook = { s, _ in if s == .original { throw LibraryError.network } }
        let s = try await r.convertAll(); #expect(s.failed == 5); #expect(r.library.live.count == 5)
    }
    /// 同一秒拍的别的实况（名字不同），在 iCloud 里也不拦着、不去下载。
    @Test func strangersDoNotBlock() async throws {
        let r = try Rig(); r.add(Self.good[0]); r.library.add(.init(name: "IMG_1.HEIC", taken: Date(timeIntervalSince1970: 1_700_000_000), photo: Data([1]), movie: Data([2]), cloud: true))
        _ = await r.scan(); #expect(try await r.convertAll().tray == 1)
    }
    /// 别的版本存的：编号对、字节不同。认下来，原片留着，不再存。
    @Test func sameOriginalOtherBytes() async throws {
        let (r, _) = try await ready(); for k in r.library.live { r.library.assets[k]!.movie! += Data([0, 0, 0, 8] + Array("free".utf8)) }
        try fresh(r); _ = await r.scan(); let s = try await r.convertAll()
        #expect(r.library.live.count == 5); #expect(s.mustKeep == 5 && s.tray == 0)
    }

    // MARK: 4 改过名的

    @Test func renamedOnesAreCountedThenChecked() async throws {
        let r = try Rig(); r.add(Self.good[0]); r.add("20230115_220810.jpg")
        for (i, n) in ["IMG_20230831_174715.jpg", "1000012345.jpg", "旅行.jpg"].enumerated() { r.add(Self.good[2], name: n, taken: Date(timeIntervalSince1970: Double(i))) }
        r.add("IMG_0001.HEIC"); let c = r.add(Self.good[1], name: "a.heic", cloud: true)
        r.library.add(.init(name: "shot.png", taken: nil, photo: Data([1])))
        var s = await r.scan(); #expect(s.found == 1); #expect(s.outside == 5); #expect(s.candidates == 2); #expect(s.phase == .done)
        await r.engine.scanEverything(); s = await r.idle()
        #expect(s.found == 4); #expect(s.outside == 0); #expect(s.phase == .askCloud && s.onWide); #expect(s.wideCloud == 1 && s.cloudLeft == 0)
        #expect(s.wideCloudBytes == Int64(r.library.assets[c]!.photo.count)); #expect(r.library.copies[c] == nil)
        await r.engine.scanCloud(wide: true); s = await r.idle(); #expect(s.found == 5); #expect(s.phase == .done)
        #expect(r.library.copies.values.allSatisfy { $0 == 1 })
        #expect(try await r.convertAll().tray == 5)
    }
    /// 以前同意过查 iCloud，也不能拿来下载整个图库；这次不查以后，再点又重新问。
    @Test func oldConsentIsNotReused() async throws {
        let r = try Rig(); r.add(Self.good[0], cloud: true); let c = r.add(Self.good[1], name: "a.heic", cloud: true)
        _ = await r.scan(); await r.engine.scanCloud(); var s = await r.idle(); #expect(s.found == 1); #expect(s.phase == .done)
        await r.engine.scanEverything(); s = await r.idle(); #expect(s.phase == .askCloud && s.onWide); #expect(r.library.copies[c] == nil)
        await r.engine.skipCloudForNow(wide: true); s = await r.idle(); #expect(s.phase == .done); #expect(s.wideCloud == 1)
        await r.engine.scanEverything(); #expect(await r.idle().phase == .askCloud)
    }
    @Test func newRenamedOnesStayCounted() async throws {
        let r = try Rig(); r.add(Self.good[0]); _ = await r.scan(); await r.engine.scanEverything(); _ = await r.idle()
        r.add(Self.good[2], name: "x.jpg"); #expect(await r.scan().outside == 1)
        r.library.drop(r.library.assets.filter { $0.value.name == "x.jpg" }.map(\.key)); #expect(await r.scan().outside == 0)
    }

    // MARK: 5 别的牌子

    static func branded(_ make: String) -> Data { ConvertTests.renamed(Rig.data(good[2]), "samsung", make.padding(toLength: 7, withPad: "\0", startingAt: 0)) }
    @Test func otherBrandsAreHeldBack() async throws {
        let r = try Rig()
        for (i, m) in ["Xiaomi", "Google", "HUAWEI"].enumerated() { r.library.add(.init(name: "2023082\(i)_174715.jpg", taken: nil, photo: Self.branded(m))) }
        let none = r.library.add(.init(name: "20230828_174715.jpg", taken: Date(), photo: Self.branded("")))
        let s = await r.scan()
        #expect(try Core.Info.of(Self.branded("Xiaomi")).make == "Xiaomi"); #expect((try Core.Info.of(Self.branded("")).make ?? "").isEmpty)
        #expect(s.otherBrand == 3); #expect(try r.ledger.found().map(\.id) == [none])
        #expect(try await r.convertAll().run?.total == 1); #expect(r.library.live.count == 1)
    }

    // MARK: 6 顺手的

    @Test func detailsAreCheckedAndFilledIn() async throws {
        let r = try Rig(); let id = r.add(Self.good[0]); r.library.assets[id]!.favorite = true; r.library.assets[id]!.place = 0.5; r.library.assets[id]!.albums = ["旅行"]
        r.library.forget = { $0.taken = nil; $0.favorite = false; $0.place = nil; $0.albums = [] }
        _ = await r.scan(); var s = try await r.convertAll()
        #expect(s.tray == 1 && s.run?.unmatched == 0); #expect(r.library.fixed == 1)
        let new = r.library.assets[try r.ledger.item(id)!.newID!]!; #expect(new.favorite && new.albums == ["旅行"] && new.place == 0.5 && new.taken != nil)
        let q = try Rig(); let b = q.add(Self.good[0]); q.library.assets[b]!.favorite = true; q.library.stubborn = true; q.library.forget = { $0.favorite = false }
        _ = await q.scan(); s = try await q.convertAll(); #expect(s.tray == 0 && s.mustKeep == 1 && s.run?.unmatched == 1)
        #expect(try q.ledger.item(b)!.notes.contains { $0.code == "detail_favorite" })
    }
    @Test func comingBackWhileStoppingGoesOn() async throws {
        let r = try Rig(); Self.good.forEach { r.add($0) }; _ = await r.scan(); let e = r.engine, n = Counter()
        r.library.hook = { s, _ in if s == .saved, n.up() == 1 { try await Task.sleep(for: .milliseconds(150)) } }
        try await e.convert(nil); while n.value == 0 { try await Task.sleep(for: .milliseconds(2)) }
        let h = Task { await e.halt() }; try await Task.sleep(for: .milliseconds(30)); await e.wake(); await h.value
        let s = await r.idle(); #expect(s.run?.running == false); #expect(s.run?.done == 5)
    }
    @Test func cellularIsForThisTimeOnly() async throws {
        let r = try Rig(); r.device.net = .init(online: true, metered: true); r.add(Self.good[0], cloud: true)
        _ = await r.scan(); await r.engine.scanCloud(cellular: true); #expect(await r.idle().found == 1)
        let s = try await r.convertAll(); #expect(s.failed == 1); #expect(try r.ledger.failed().first?.fail == .wifi)   // 转换不用流量
        let c = r.add(Self.good[1], cloud: true); #expect(await r.scan().phase == .waitingWiFi); #expect(r.library.copies[c] == nil)
    }
}
@Suite struct WordingTests {
    static let apple = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    static func read(_ p: String) throws -> String { try String(contentsOf: apple.appendingPathComponent(p), encoding: .utf8) }

    /// 核心的头文件和代码里出现的每个代号，这边都认识；认识的每个都有中英文案。
    @Test func everyCodeHasWords() throws {
        let known = Set(NoteKind.allCases.map(\.rawValue)), form = /\b(?:samsung|movie|maker|hdr|no_capture|time_from|android_mark)_[a-z_]+\b/
        var codes = Set<String>()
        let header = try Self.read("Engine/Frameworks/StillMovesCore.xcframework/ios-arm64/Headers/stillmoves.h")
        let part = header[try #require(header.range(of: "Codes:")).upperBound..<(try #require(header.range(of: "A file with its real name"))).lowerBound]
        codes.formUnion(part.matches(of: form).map { String($0.output) })
        #expect(codes.contains("android_mark_unusual")); #expect(codes.count >= 17)
        #expect(codes.subtracting(known).isEmpty, "\(codes.subtracting(known))")
        // 界面那份 switch 没有 default，漏写编译不过；这里再查每句都有英文
        let code = try Self.read("App/NoteText.swift"), table = try Self.read("scripts/strings.tsv").split(separator: "\n").map { $0.split(separator: "\t", maxSplits: 1).map(String.init) }
        for k in NoteKind.allCases { #expect(code.contains(".\(k)"), "\(k)") }
        #expect(!code.contains("default:"))
        let said = code.matches(of: /String\(localized: "([^"\\]+)"\)/).map { String($0.output.1) }; #expect(said.count >= 20)
        for t in said { #expect(table.contains { $0[0] == t && $0.count == 2 && !$0[1].isEmpty }, "\(t)") }
        #expect(code.contains("其他：\\(detail.isEmpty ? code : detail)"))
    }
}
@Suite struct TapTests {
    @Test func hammeringMarksOnlyOne() {
        var g = TapGuard(), marked = 0
        // 每秒五下，连点三秒：只算第一下
        for k in 0..<15 { let t = 10 + Double(k) * 0.2; if g.accept(at: t) { marked += 1; g.hold(at: t) } }
        #expect(marked == 1)
        let early = g.accept(at: 13.3), later = g.accept(at: 14.2)
        #expect(!early)          // 刚停手，还不算
        #expect(later)           // 停了一会儿，算
    }
    @Test func slowTapsAllCount() {
        var g = TapGuard(), marked = 0
        for k in 0..<5 { let t = Double(k) * 1.0; if g.accept(at: t) { marked += 1; g.hold(at: t) } }
        #expect(marked == 5)
    }
    /// 标错了随时能改回来。
    @Test func aMarkCanBeTakenBack() async throws {
        let (r, ids) = try await ReviewTests().ready()
        try r.ledger.setTray([ids[0]], .marked); #expect(try r.ledger.tray().filter { $0.tray == .marked }.count == 1)
        #expect(try r.ledger.setTray([ids[0]], .kept).isEmpty); #expect(try r.ledger.item(ids[0])?.tray == .kept)
        _ = await r.remover().remove(ids); #expect(r.library.assets[ids[0]] != nil)
    }
}
extension Core.Info {
    static func of(_ d: Data) throws -> Core.Info {
        let f = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString); try d.write(to: f); defer { try? FileManager.default.removeItem(at: f) }
        return try Core.inspect(f)
    }
}
