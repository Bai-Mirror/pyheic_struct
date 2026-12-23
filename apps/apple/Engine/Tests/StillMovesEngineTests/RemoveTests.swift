import Foundation
import Testing
@testable import StillMovesEngine

@Suite struct RemoveTests {
    func ready() async throws -> (Rig, [String]) {
        let r = try Rig(); let ids = ConvertTests.good.map { r.add($0) }; r.add("20230505_101010.heic")
        _ = await r.scan(); _ = try await r.convertAll()
        r.library.deleteAnswer = { [l = r.library] in l.drop($0); return .finished }
        return (r, ids)
    }

    @Test func deletesExactlyWhatWasAsked() async throws {
        let (r, ids) = try await ready(); let live = Set(r.library.live)
        let x = await r.remover().remove([ids[0], ids[2]])
        #expect(x.outcome == .finished); #expect(Set(x.deleted) == [ids[0], ids[2]]); #expect(x.withheld.isEmpty)
        #expect(r.library.prompts.map(Set.init) == [[ids[0], ids[2]]])
        #expect(Set(r.library.live) == live); #expect(try r.ledger.tray().count == 3)
        let s = await r.scan(); #expect(s.converted == 6); #expect(s.found == 0)
    }
    /// 必须留的、没转过的、程序自己存的新照片、乱写的编号：都不会交给系统。
    @Test func refusesEverythingElse() async throws {
        let (r, ids) = try await ready()
        let must = try r.ledger.mustKeep().map(\.id), other = r.add("20230831_174715.heic", name: "20240101_000000.heic")
        #expect(must.count == 1)
        let x = await r.remover().remove(must + [other, "nonsense"] + r.library.live)
        #expect(x.outcome == .nothing); #expect(r.library.prompts.isEmpty)
        try r.ledger.setTray(must, .marked); #expect(try r.ledger.mustKeep().count == 1)
        try r.ledger.setTray([ids[0]], .kept)
        _ = await r.remover().remove(ids); #expect(r.library.assets[ids[0]] != nil); #expect(r.library.prompts.count == 1)
    }
    @Test func deniedChangesNothing() async throws {
        let (r, ids) = try await ready(); r.library.deleteAnswer = { _ in .denied }
        let x = await r.remover().remove(ids)
        #expect(x == RemovalReport(outcome: .denied, asked: 5)); #expect(try r.ledger.tray().count == 5); #expect(ids.allSatisfy { r.library.assets[$0] != nil })
        try r.reopen(); _ = await r.scan(); #expect(r.library.prompts.count == 1)   // 不会自己再弹
    }
    @Test func partial() async throws {
        let (r, ids) = try await ready(); r.library.deleteAnswer = { [l = r.library] in l.drop(Array($0.prefix(2))); return .finished }
        let x = await r.remover().remove(ids)
        #expect(x.outcome == .finished); #expect(x.deleted.count == 2); #expect(try r.ledger.tray().count == 3)
    }
    @Test func errorAfterSomeAreGone() async throws {
        let (r, ids) = try await ready(); r.library.deleteAnswer = { [l = r.library] in l.drop(Array($0.prefix(1))); throw LibraryError.other("x") }
        let x = await r.remover().remove(ids); #expect(x.outcome == .failed); #expect(x.deleted.count == 1); #expect(try r.ledger.tray().count == 4)
    }
    @Test func silenceThenLateYes() async throws {
        let (r, ids) = try await ready(); let gate = Counter()
        r.library.deleteAnswer = { [l = r.library] k in while gate.value == 0 { try await Task.sleep(for: .milliseconds(5)) }; l.drop(k); return .finished }
        let m = r.remover(timeout: .milliseconds(80))
        let told = Counter()
        var x = await m.remove(ids, settled: { if $0.outcome == .finished, $0.deleted.count == 5 { _ = told.up() } }); #expect(x.outcome == .waiting); #expect(x.deleted.isEmpty); #expect(await m.waitingForSystem)
        x = await m.remove(ids); #expect(x.outcome == .waiting); #expect(r.library.prompts.count == 1)   // 不叠第二个框
        #expect(try r.ledger.tray().count == 5)
        _ = gate.up(); try await Task.sleep(for: .milliseconds(150))
        #expect(await !m.waitingForSystem); #expect(told.value == 1); #expect(try r.ledger.tray().isEmpty); #expect(try ids.allSatisfy { try r.ledger.item($0)?.tray == .deleted })
    }
    @Test func newPhotoIsCheckedAgain() async throws {
        let (r, ids) = try await ready(); let new = try ids.map { try r.ledger.item($0)!.newID! }
        r.library.drop([new[0]])                                         // 新照片被删了
        r.library.assets[new[1]]!.movie = nil                            // 不再是实况
        r.library.assets[new[2]]!.photo = Data([1, 2, 3])                // 坏了
        r.library.assets[new[3]]!.cloud = true                           // 在 iCloud，取不到
        r.library.assets[ids[4]]!.edited = true                          // 原片后来又改过
        let x = await r.remover().remove(ids)
        #expect(x.outcome == .nothing); #expect(r.library.prompts.isEmpty)
        #expect(x.withheld == [ids[0]: .newPhotoGone, ids[1]: .newPhotoBad, ids[2]: .newPhotoBad, ids[3]: .newPhotoUnreachable, ids[4]: .editedSince])
        // 新照片没了的，从此不再提
        _ = await r.scan(); #expect(try r.ledger.item(ids[0])?.tray == .lost)
    }
    @Test func accessGoneMeansUnknown() async throws {
        let (r, ids) = try await ready()
        r.library.deleteAnswer = { [l = r.library] _ in l.accessNow = .none; throw LibraryError.denied }
        let x = await r.remover().remove(ids); #expect(x.outcome == .failed); #expect(x.deleted.isEmpty); #expect(try r.ledger.tray().count == 5)
    }
    @Test func restoredOriginalIsNotOfferedAgain() async throws {
        let (r, ids) = try await ready(); let back = r.library.assets[ids[0]]!
        _ = await r.remover().remove([ids[0]])
        r.library.assets[ids[0]] = back
        #expect(try r.ledger.item(ids[0])?.tray == .deleted)
        try r.ledger.addCandidates([AssetInfo(id: ids[0], filename: back.name, taken: back.taken)])
        let s = await r.scan(); #expect(s.tray == 4); #expect(s.found == 0); #expect(try r.ledger.item(ids[0])?.tray == .kept)
    }
}
