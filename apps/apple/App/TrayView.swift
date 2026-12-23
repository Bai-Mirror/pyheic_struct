import StillMovesEngine
import SwiftUI

struct TrayView: View {
    @Environment(AppModel.self) private var model
    private var s: Snapshot { model.snapshot }

    var body: some View {
        Group { if s.tray == 0 && !model.removing { empty } else { full } }
            .navigationTitle("待删除").navigationBarTitleDisplayMode(.inline)
            .onAppear { model.refreshTray() }
            .onDisappear { if model.path.isEmpty, !model.removing, model.notice != .waiting { model.notice = nil; model.withheld = 0 } }
    }

    @ViewBuilder private var banner: some View {
        switch model.notice {
        case .denied(let n): Banner(.plain, "info.circle", "没有删", "刚才在系统的确认里选了“不允许”。\(n) 张原片都还在这里，什么都没变。")
        case .waiting: Banner(.plain, "clock", "系统还没回应", "确认框已经弹出来了，可能被别的界面挡住。这时名单改不了：想留着，就在框里点“不允许”，再回来改。结果出来以前不会弹第二次。")
        case .failed: Banner(.warning, "exclamationmark.triangle", "这次没有删完", "系统没有删掉它们，或者只删了一部分。还在这里的就是还没删的，可以再试一次。")
        case .deleted(let n, let b): Banner(.success, "checkmark.circle", "删掉了 \(n) 张原片", "30 天内可以在相册的“最近删除”里找回。过了 30 天，才会真正腾出 \(bytesText(b))。")
        case .kept(let n): Banner(.success, "checkmark.circle", "\(n) 张原片都留着", "它们还在相册里，和新的实况照片排在一起。")
        case .checking(let n, let all): Banner(.plain, "checkmark.shield", "正在核对新照片", "删之前先确认新的都在、都会动：\(n) / \(all)")
        case .withheld, nil: EmptyView()
        }
        if model.withheld > 0 { Banner(.warning, "exclamationmark.triangle", "有 \(model.withheld) 张没有删", "它们的新照片不在了、取不下来或核对不过，或者照片后来又改过、现在看不到。为了不丢照片，原片都留着。") }
    }
    @ViewBuilder private var mustKeep: some View {
        if s.mustKeep > 0 { Rows { Row("shield", Text("另有 \(s.mustKeep) 张要留着"), Text("删了会丢东西，所以没放进来。看看会丢什么")) { model.path.append(.mustKeep) } } }
    }

    private var empty: some View {
        Page(steps: model.notice == nil ? nil : 4) {
            banner
            switch model.notice {
            case .deleted: Empty(icon: "tray", title: "这里空了", text: "新的实况照片都在相册里。")
            case .kept: Empty(icon: "tray", title: "这里空了", text: "以后想删，在相册里直接删就行。")
            default: Empty(icon: "tray", title: "没有等着处理的原片", text: "照片转好以后，原片会先放到这里，等你决定留还是删。这个 App 自己从不删照片。")
            }
            mustKeep
        } bar: { Pill(.outline, "回到首页") { model.notice = nil; model.withheld = 0; model.path.removeAll() } }
    }

    private var full: some View {
        let looked = s.marked > 0 || s.kept > 0
        return Page(steps: 3, watch: noticeKind) {
            banner
            Card {
                Figure(number: s.tray, after: "张原片等你决定")
                if looked {
                    Caption("你留下了 \(s.kept) 张，它们已经从这里移走。剩下的里面，\(s.marked) 张标了要删，\(s.tray - s.marked) 张还没看。")
                } else {
                    Caption("共 \(bytesText(s.trayBytes))。它们的新版本（会动的实况照片）已经在相册里了。")
                }
            }
            if s.tray > 3, !samples.isEmpty {
                Card {
                    Text("先抽 \(samples.count) 张对比").style(.heading).accessibilityAddTraits(.isHeader)
                    Caption("程序挑了最早、最大和最近的各一张。新旧看着一样，再整批处理。")
                    HStack(spacing: Gap.s2) {
                        ForEach(Array(samples.enumerated()), id: \.element.id) { n, i in
                            Button { model.path.append(.compare(start: i.id)) } label: { Thumb(id: i.id).frame(maxWidth: 120) }.buttonStyle(.plain).accessibilityLabel(Text("对比第 \(n + 1) 张")).disabled(model.locked)
                        }
                    }
                }
            }
            mustKeep
            VStack(alignment: .leading, spacing: Gap.s2) {
                Tint.line.frame(height: 1).padding(.vertical, Gap.s4).accessibilityHidden(true)
                Text("整批处理").style(.heading).accessibilityAddTraits(.isHeader)
                Caption("删的时候系统会再问一次。删掉的在相册的“最近删除”里留 30 天，随时能找回。")
                Group {
                    if s.marked > 0 {
                        Pill(.danger, "删掉标了的 \(s.marked) 张", icon: "trash") { model.remove(markedOnly: true) }
                        if s.tray > s.marked { Pill(.outline, "不看了，\(s.tray) 张都删掉") { model.remove(markedOnly: false) } }
                        Pill(.plain, "剩下的都留着") { model.keepRest() }
                    } else {
                        Pill(.danger, "删掉这 \(s.tray) 张原片", icon: "trash") { model.remove(markedOnly: false) }
                        Pill(.plain, "都留着") { model.keepRest() }
                    }
                }.disabled(model.locked)
            }
        } bar: { Pill(.primary, looked ? "接着对比" : "逐张对比") { model.path.append(.compare(start: nil)) }.disabled(model.locked) }
    }
    /// 提示条换了一种（核对的进度变了不算）。
    private var noticeKind: Int { switch model.notice { case nil: 0; case .checking: 1; case .denied: 2; case .waiting: 3; case .failed: 4; case .deleted: 5; case .kept: 6; case .withheld: 7 } }
    /// 最早、最大、最近各一张。
    private var samples: [Item] {
        let all = model.trayItems; guard let a = all.first, let z = all.last, let big = all.max(by: { $0.bytes < $1.bytes }) else { return [] }
        var out = [a]; for i in [big, z] where !out.contains(where: { $0.id == i.id }) { out.append(i) }
        return out
    }
}

/// 逐张对比。留、删只是记下，最后一起删。
struct CompareView: View {
    var start: String?
    @Environment(AppModel.self) private var model
    @Environment(\.demo) private var demo
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var type
    @State private var ids: [String] = []
    @State private var at = 0
    @State private var showNew = true
    @State private var result: Comparison?
    @State private var tried = false
    @State private var wide = false
    @State private var taps = TapGuard()
    @State private var armed = true
    @State private var pressed = 0

    private var item: Item? { ids.indices.contains(at) ? model.trayItems.first { $0.id == ids[at] } ?? (try? model.engine?.ledger.item(ids[at])) ?? nil : nil }

    var body: some View {
        Page(wideMain: true, barInRow: true, note: model.locked ? "正在删，名单先不能改。" : "先记下你的选择。最后一起删，到时系统会再问一次。") {
            if let i = item {
                // 竖拍的照片框也是竖的
                let ratio: CGFloat = i.pixels > 0 ? (shape(i)) : 4 / 3
                if wide {
                    HStack(alignment: .top, spacing: Gap.s4) { new(i, ratio); old(i, ratio) }
                } else if type.isAccessibilitySize {
                    // 系统的分段控件不跟着字号放大，字特别大时干脆两张都摆出来
                    new(i, ratio); old(i, ratio)
                } else {
                    Picker("看哪一张", selection: $showNew) { Text("新的 · 会动").tag(true); Text("原片 · 不动").tag(false) }.pickerStyle(.segmented).controlSize(.large)
                    if showNew { new(i, ratio) } else { old(i, ratio) }
                }
                HStack(spacing: Gap.s2) {
                    Round(icon: "chevron.left", label: "上一张", outlined: true) { go(-1) }.disabled(at == 0).opacity(at == 0 ? 0.35 : 1)
                    VStack(spacing: 0) {
                        Text(verbatim: i.name).style(.numeric)
                        if let t = i.taken { Text(verbatim: t.formatted(date: .long, time: .shortened)).style(.caption, Tint.muted) }
                        if i.tray == .marked { Tag(.danger, "标了要删", icon: "trash").padding(.top, Gap.s1) }
                        if i.tray == .kept { Tag(.success, "留着", icon: "checkmark.circle").padding(.top, Gap.s1) }
                    }.multilineTextAlignment(.center).frame(maxWidth: .infinity)
                    Round(icon: "chevron.right", label: "下一张", outlined: true) { go(1) }.disabled(at + 1 >= ids.count).opacity(at + 1 >= ids.count ? 0.35 : 1)
                }
                facts(i)
            }
        } bar: {
            Pill(.outline, "留着原片") { decide(.kept) }.disabled(model.locked)
            Pill(.danger, "删掉原片", icon: "trash") { mark() }.disabled(model.locked).opacity(armed ? 1 : 0.45)
        }
        .onGeometryChange(for: Bool.self) { $0.size.width >= 600 } action: { wide = $0 }
        .navigationTitle(ids.isEmpty ? Text("逐张对比") : Text("第 \(at + 1) 张，共 \(ids.count) 张")).navigationBarTitleDisplayMode(.inline)
        .task(id: pressed) { guard !armed else { return }; try? await Task.sleep(for: .seconds(taps.pause)); if !Task.isCancelled { armed = true } }
        .onAppear {
            rest()
            guard ids.isEmpty else { return }
            model.refreshTray(); ids = model.trayItems.map(\.id)
            at = start.flatMap { ids.firstIndex(of: $0) } ?? model.trayItems.firstIndex { $0.tray == .undecided } ?? 0
        }
        .task(id: ids.indices.contains(at) ? ids[at] : "") {
            result = nil; tried = false
            guard let i = item else { return }
            if demo { result = Comparison(samePicture: true, sameTime: true, samePlace: true, hdr: .kept, oldBytes: i.bytes, newBytes: i.newBytes) }
            else { let r = await model.engine?.compare(i); if !Task.isCancelled { result = r; tried = true } }
        }
    }
    private func shape(_ i: Item) -> CGFloat {
        guard !demo, let a = asset(i.id), a.pixelHeight > 0 else { return 4 / 3 }
        return min(max(CGFloat(a.pixelWidth) / CGFloat(a.pixelHeight), 0.6), 2)
    }
    private func new(_ i: Item, _ r: CGFloat) -> some View { Framed(id: demo ? i.id : i.newID ?? "", live: true, ratio: r, caption: "新的实况照片 · 按住会动", alt: "新的实况照片") }
    private func old(_ i: Item, _ r: CGFloat) -> some View { Framed(id: i.id, live: false, ratio: r, caption: "三星原片 · 在 iPhone 上不动", alt: "三星原片，不会动") }

    private func facts(_ i: Item) -> some View {
        Rows {
            Row("photo", Text("画面")) { check(result?.samePicture, yes: "一样", no: "不一样") }
            Row("clock", Text("拍摄时间和地点")) { check(result.map { $0.sameTime && $0.samePlace }, yes: "一样", no: "不一样") }
            Row("sun.max", Text("HDR")) {
                switch result?.hdr { case .kept: Tag(.success, "留着", icon: "checkmark.circle"); case .never: Tag(.plain, "原来就没有"); case .lost: Tag(.warning, "没留住", icon: "exclamationmark.triangle"); case nil: pending }
            }
            Row("doc", Text("大小"), Text("原片 \(bytesText(result?.oldBytes ?? i.bytes))，新的 \(bytesText(result?.newBytes ?? i.newBytes))"))
            if i.notes.contains(where: { $0.code == "samsung_note" && !$0.detail.hasPrefix("Image_UTC_Data") || $0.code == "movie_lens" }) { Row("info.circle", Text("没带过来的"), Text("三星自己的小记录，比如水印文字、拍摄模式。不影响照片")) }
            ForEach(i.notes.filter { !$0.important && $0.worthSaying }.lines, id: \.self) { Row("info.circle", Text(verbatim: $0)) }
        }
    }
    @ViewBuilder private func check(_ ok: Bool?, yes: LocalizedStringKey, no: LocalizedStringKey) -> some View {
        switch ok { case true?: Tag(.success, yes, icon: "checkmark.circle"); case false?: Tag(.warning, no, icon: "exclamationmark.triangle"); case nil: pending }
    }
    private var pending: some View { Tag(.plain, tried ? "现在比不了" : "正在比") }
    private func go(_ d: Int) { let n = at + d; if ids.indices.contains(n) { at = n; showNew = true } }
    /// 点了“删掉原片”会自动换到下一张，红按钮还在手指底下：连点的不算数，停手一小会儿才重新能点。
    private func mark() {
        if taps.accept(at: CACurrentMediaTime()) { decide(.marked) }
        rest()
    }
    private func rest() { taps.hold(at: CACurrentMediaTime()); armed = false; pressed += 1 }
    private func decide(_ s: TrayState) {
        guard let i = item else { return }
        model.decide(i.id, s)
        if at + 1 < ids.count { go(1) } else { dismiss() }
    }
}

/// 必须留的原片：一张一张写清删了会丢什么。
struct MustKeepView: View {
    @Environment(AppModel.self) private var model
    @State private var items: [Item] = []
    var body: some View {
        Page {
            Text("这些原片请留着，原因写在每张下面。").style(.body)
            LazyVStack(spacing: Gap.s3) {
                ForEach(items) { i in
                    Card {
                        HStack(alignment: .top, spacing: Gap.s3) {
                            Thumb(id: i.id, side: 44)
                            VStack(alignment: .leading, spacing: Gap.s1) { Text(verbatim: i.name).style(.numeric); ForEach(reasons(i), id: \.self) { Text($0).style(.caption, Tint.muted) } }.frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }.accessibilityElement(children: .combine)
                }
            }
        } bar: { EmptyView() }
        .navigationTitle("要留着的原片").navigationBarTitleDisplayMode(.inline).task { items = model.mustKeep() }
    }
    private func reasons(_ i: Item) -> [String] {
        if i.tray == .lost { return [String(localized: "新的实况照片已经不在相册里，这张是唯一的一份。")] }
        return i.notes.filter(\.important).lines
    }
}
