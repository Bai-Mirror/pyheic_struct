import PhotosUI
import StillMovesEngine
import SwiftUI

struct HomeView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    private var s: Snapshot { model.snapshot }

    var body: some View {
        Group {
            if model.broken { broken } else { content }
        }.toolbar(.hidden, for: .navigationBar).navigationTitle("照样")
    }

    private var broken: some View {
        Page(header: true, main: { Empty(icon: "xmark.circle", title: "记录打不开", text: "没有它就分不清哪些转过、哪些没转过，所以先不动相册。照片都还在。重开 App 试试；还不行，多半是手机空间满了。", danger: true) }, bar: { EmptyView() }, aside: { EmptyView() })
    }

    @ViewBuilder private var content: some View {
        switch model.home {
        case .welcome: WelcomeView()
        case .denied: denied
        case .limited: limited
        case .scanning: scanning
        case .askCloud: askCloud
        case .paused:
            screen { scanCard({ Tag(.plain, "已暂停", icon: "pause") }, note: "停在第 \(s.checked) 张。什么时候接着查都行，不会重头来。") } bar: { Pill(.primary, "接着查", icon: "play") { model.resume() }; convertFound }
        case .waitingWiFi:
            screen {
                Banner(.plain, "wifi", "等连上 Wi‑Fi 再接着查", "现在用的是流量。剩下 \(left) 张还要下载约 \(bytesText(leftBytes))，连上 Wi‑Fi 会自己接着来。")
                scanCard { Tag(.plain, "等 Wi‑Fi", icon: "wifi") }
            } bar: { foundPrimary; Pill(.outline, "这次用流量查") { model.scanCloud(wide: s.onWide, cellular: true) } }
        case .offline:
            screen {
                Banner(.plain, "wifi.slash", "现在没有网络", "手机里的照片已经查完，能照常转。在 iCloud 的 \(left) 张，等有网了会自己接着查。")
                scanCard { Tag(.plain, "等网络", icon: "wifi.slash") }
            } bar: { foundPrimary }
        case .scanNoSpace:
            screen {
                Banner(.warning, "exclamationmark.triangle", "手机空间不够接着查", "查 iCloud 里的照片要先临时放下原图。清出一点空间再接着查，查过的不会重来。")
                scanCard { Tag(.plain, "停下了", icon: "pause") }
            } bar: { Pill(.primary, "接着查", icon: "play") { model.resume() }; convertFound }
        case .none: none
        case .one: one
        case .many: many
        case .storage(let need, let fits, let total): storage(need, fits, total)
        case .converting: converting
        case .doneAll: doneAll
        case .donePart: donePart
        case .doneFail: doneFail
        case .idle: idle
        }
    }

    // MARK: 拼屏

    private func screen<M: View, B: View>(row: Bool = false, note: LocalizedStringKey? = nil, steps: Bool = true, @ViewBuilder main: () -> M, @ViewBuilder bar: () -> B) -> some View {
        Page(header: true, steps: steps ? model.step : nil, barInRow: row, note: note, main: main, bar: bar, aside: { others })
    }
    private var others: some View {
        Rows {
            Row("tray", Text("待删除"), s.tray > 0 ? Text("\(s.tray) 张原片等你决定") : Text("现在是空的")) { model.path.append(.tray) }
            Row("iphone", Text("发给三星手机"), Text("把实况照片转成三星能认的文件")) { model.path.append(.reverse) }
        }
    }
    private func scanCard<T: View>(@ViewBuilder _ status: () -> T, note: LocalizedStringKey? = nil) -> some View {
        Card {
            status()
            Figure(before: "找到", number: s.found, after: "张不会动的三星照片")
            Progress(value: s.candidates == 0 ? 0 : Double(s.checked) / Double(s.candidates), text: "查了 \(s.checked) 张，共 \(s.candidates) 张")
            if let note { Caption(note) }
        }
    }
    @ViewBuilder private var convertFound: some View { if s.found > 0 { Pill(.soft, "先转这 \(s.found) 张") { model.convert() } } }
    @ViewBuilder private var foundPrimary: some View { if s.found > 0 { Pill(.primary, "先转这 \(s.found) 张") { model.convert() } } }

    // MARK: 权限

    private var denied: some View {
        screen(note: "“发给三星手机”不用相册权限，现在就能用。", steps: false) {
            Empty(icon: "lock", title: "还看不到相册", text: "没有相册权限，就找不出哪些照片不会动。打开以后，照片也不会离开这台手机。")
            VStack(alignment: .leading, spacing: Gap.s2) { Numbered(number: 1, text: "点下面的“去设置打开”"); Numbered(number: 2, text: "点“照片”"); Numbered(number: 3, text: "选“所有照片”，再回来") }
        } bar: { Pill(.primary, "去设置打开") { settings() } }
    }
    private var limited: some View {
        screen(note: "改成所有照片要去系统设置里点一下，改完会自己回来。", steps: false) {
            Card {
                Tag(.warning, "部分照片", icon: "exclamationmark.triangle")
                Figure(before: "现在只能看到", number: s.libraryCount, after: "张照片")
                Caption("相册里其余的照片看不到，所以找不全。以后清原片，系统也只让删你选过的。")
            }
            Rows { Row("plus", Text("再多选几张"), Text("打开系统的选择器，把要查的照片加进来")) { more() } }
        } bar: { Pill(.primary, "改成所有照片") { settings() }; Pill(.soft, "先查这 \(s.libraryCount) 张") { model.acceptLimited() } }
    }
    private func settings() { if let u = URL(string: UIApplication.openSettingsURLString) { openURL(u) } }
    private func more() {
        guard let c = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow?.rootViewController }).first else { return }
        PHPhotoLibrary.shared().presentLimitedLibraryPicker(from: c)
    }

    // MARK: 扫描

    private var scanning: some View {
        screen(row: s.found > 0) {
            if let n = s.resumedAt { Banner(.plain, "arrow.clockwise", "接着上次的查", "上次停在第 \(n) 张，没有重头来。") }
            if s.phase == .cloud {
                scanCard({ Busy(text: "正在查 iCloud 里的照片") }, note: "已下载 \(bytesText(s.downloaded))，还剩约 \(bytesText(leftBytes))。可以去做别的：关掉再打开，会从这里接着查。")
            } else {
                scanCard({ Busy(text: "正在查手机里的照片") }, note: "相册里 \(s.libraryCount) 张，文件名像三星拍的有 \(s.candidates - s.wide) 张。先查已经在手机里的。")
            }
        } bar: { Pill(.outline, "暂停", icon: "pause") { model.pause() }; convertFound }
    }
    private var askCloud: some View {
        screen {
            scanCard { Tag(.success, "手机里的查完了", icon: "checkmark.circle") }
            Card {
                Text("还有 \(left) 张在 iCloud").style(.heading).accessibilityAddTraits(.isHeader)
                if s.onWide { Text("这些的文件名不像三星拍的，多半不是。").style(.body) }
                Text("它们的原图没存在手机里，要先下载才能查，一共约 \(bytesText(leftBytes))。查完系统会自己腾掉。").style(.body)
                if !s.cloudBytesKnown { Caption("这个大小是按像素估的，实际可能差一些。") }
                if s.network.online && !s.network.metered { Caption("现在连着 Wi‑Fi。分批下载，随时能暂停。") } else { Caption("现在没连 Wi‑Fi。点了以后会等连上再查，不用流量。") }
            }
            Rows { Row("xmark", Text("这些先不查"), Text("以后想查，在首页点“接着查”")) { model.skipCloud(wide: s.onWide) } }
        } bar: { Pill(.primary, "用 Wi‑Fi 接着查") { model.scanCloud(wide: s.onWide) }; convertFound }
    }

    // MARK: 结果

    private var left: Int { s.onWide ? s.wideCloud : s.cloudLeft }
    private var leftBytes: Int64 { s.onWide ? s.wideCloudBytes : s.cloudBytes }
    private var allSeen: Bool { s.access == .full && s.unreadable == 0 && s.outside == 0 && s.cloudLeft == 0 && s.wideCloud == 0 }
    private var doneTag: LocalizedStringKey { allSeen ? "查完了" : s.access != .full ? "能看到的查完了" : s.outside > 0 ? "名字像三星的查完了" : s.cloudLeft + s.wideCloud > 0 ? "手机里的查完了" : "能读的都查完了" }
    /// 哪些没查，一项一项写出来；都查过就什么也不写。
    @ViewBuilder private var unchecked: some View {
        if s.access != .full {
            Banner(.plain, "info.circle", "只查了你选的照片", "现在只能看到 \(s.libraryCount) 张，相册里其余的没有查。")
            Rows {
                Row("plus", Text("再多选几张"), Text("打开系统的选择器，把要查的照片加进来")) { more() }
                Row("photo", Text("改成所有照片"), Text("在系统设置里改")) { settings() }
            }
        }
        if s.cloudLeft + s.wideCloud + s.outside > 0 {
            Rows {
                if s.cloudLeft > 0 { Row("icloud", Text("iCloud 里还有 \(s.cloudLeft) 张没查"), Text("约 \(bytesText(s.cloudBytes))。点这里接着查")) { model.scanCloud(wide: false) } }
                if s.outside > 0 { Row("magnifyingglass", Text("全都查一遍"), Text("另有 \(s.outside) 张文件名不像三星拍的，没有查。改过名的三星照片可能在里面。手机里的直接查，iCloud 里的会先问你")) { model.scanEverything() } }
                if s.wideCloud > 0 { Row("icloud", Text("名字不像的，iCloud 里还有 \(s.wideCloud) 张没查"), Text("约 \(bytesText(s.wideCloudBytes))。点这里接着查")) { model.scanCloud(wide: true) } }
            }
        }
        if s.otherBrand > 0 { Fact("info.circle", "另有 \(s.otherBrand) 张动态照片不是三星拍的，或看不出是什么手机：这次没有转，照片没动。别的牌子即将支持。") }
    }
    @ViewBuilder private var unreadable: some View {
        if s.unreadable > 0 { Rows { Row("arrow.clockwise", Text("有 \(s.unreadable) 张读不出来"), Text("没有算进去。点这里重新试")) { model.rescan() } } }
    }
    private var none: some View {
        screen {
            Empty(icon: "photo", title: "没找到不会动的三星照片", text: s.wide > 0 ? "查了 \(s.checked) 张，里面没有会动的三星照片。相册里的照片一张没动。" : "查了 \(s.checked) 张文件名像三星拍的，里面没有会动的三星照片。相册里的照片一张没动。")
            unchecked
            unreadable
            VStack(alignment: .leading, spacing: Gap.s2) { Fact("clock", "以后有新照片存进来会自动查。什么时候查由系统安排，不一定马上。"); Fact("info.circle", "小米、华为的动态照片：即将支持。") }
        } bar: { Pill(.outline, "再查一遍", icon: "arrow.clockwise") { model.rescan() } }
    }
    private var one: some View {
        screen {
            Card {
                Figure(before: "找到", number: 1, after: "张不会动的三星照片")
                if let i = s.samples.first {
                    Framed(id: i.id, live: false, ratio: 4 / 3, caption: "这张现在不会动", alt: "找到的那张照片")
                    Text(verbatim: i.name).style(.numeric)
                    if let t = i.taken { Text(verbatim: t.formatted(date: .long, time: .omitted) + " · " + bytesText(i.bytes)).style(.caption, Tint.muted) }
                }
                Caption("会另存一张新的实况照片。原片先不动，放进“待删除”等你决定。")
            }
            unchecked
            unreadable
        } bar: { Pill(.primary, "转成实况照片") { model.convert() } }
    }
    private var many: some View {
        screen {
            Card {
                Tag(.success, doneTag, icon: "checkmark.circle")
                Figure(before: "找到", number: s.found, after: "张不会动的三星照片")
                HStack(spacing: Gap.s2) {
                    ForEach(s.samples) { Thumb(id: $0.id) }
                    if s.found > s.samples.count {
                        Color.clear.aspectRatio(1, contentMode: .fit).overlay { Text(verbatim: "+" + (s.found - s.samples.count).formatted()).style(.label).minimumScaleFactor(0.4).lineLimit(1).padding(2).dynamicTypeSize(...DynamicTypeSize.large) }.background(RoundedRectangle(cornerRadius: Radius.sm).fill(Tint.sunken))
                    }
                }.accessibilityHidden(true)
                if let a = s.firstDate, let b = s.lastDate { if month(a) == month(b) { Caption("\(month(a))，共 \(bytesText(s.foundBytes))。") } else { Caption("\(month(a))到\(month(b))，共 \(bytesText(s.foundBytes))。") } }
                Caption("转好以后另存为新的实况照片，要再占约 \(bytesText(s.foundBytes))。原片先放进“待删除”，由你决定留不留。")
            }
            unchecked
            unreadable
        } bar: { Pill(.primary, "全部转成实况照片") { model.convert() }; Pill(.plain, "挑着转") { model.path.append(.pick) } }
    }
    private func month(_ d: Date) -> String { d.formatted(.dateTime.year().month(.wide)) }
    private func storage(_ need: Int64, _ fits: [String], _ total: Int) -> some View {
        screen {
            Banner(.warning, "exclamationmark.triangle", "手机空间不够全部转完", "转 \(total) 张要再占约 \(bytesText(need))，手机只剩 \(bytesText(s.freeBytes))。")
            Card {
                Figure(before: "放得下", number: fits.count, after: "张")
                Progress(value: Double(fits.count) / Double(max(1, total)), text: "\(fits.count) 张，共 \(total) 张", mood: .warning)
                Caption("剩下的 \(total - fits.count) 张留在这里，腾出空间后接着转。原片一张没动。")
            }
        } bar: {
            if !fits.isEmpty { Pill(.primary, "先转放得下的 \(fits.count) 张") { model.convertFitting() } }
            Pill(.outline, "去清空间") { settings() }
            Pill(.plain, "先不转") { model.storage = nil }
        }
    }

    // MARK: 转

    private var run: RunInfo { s.run ?? RunInfo(total: 0, done: 0, running: false) }
    private var converting: some View {
        screen {
            Card {
                Busy(text: "正在转成实况照片")
                Figure(before: "转好", number: run.done, after: "张，共 \(run.total) 张")
                Progress(value: Double(run.done + run.failed) / Double(max(1, run.total)), text: "\(run.done + run.failed) / \(run.total)")
                Caption("每张存好以后都会从相册里取出来核对一遍。中途停下也没关系，转好的已经存进相册。")
            }
        } bar: { Pill(.outline, "停下") { model.stop() } }
    }
    @ViewBuilder private var keepRow: some View {
        if s.mustKeep > 0 { Rows { Row("shield", Text("\(s.mustKeep) 张原片要留着"), Text("删了会丢东西。点这里看会丢什么")) { model.path.append(.mustKeep) } } }
    }
    private var doneAll: some View {
        Page(header: true, steps: 3, top: {
            Satin { Text("\(run.done) 张都会动了").style(.title).accessibilityAddTraits(.isHeader); Text("去相册里按住一张，看它动起来。").style(.voice) }
        }, main: {
            VStack(alignment: .leading, spacing: Gap.s2) {
                Fact("checkmark", "新的实况照片已经存进相册，就排在原片旁边。", plain: false)
                if run.unmatched == 0 { Fact("checkmark", "拍摄时间、地点、收藏、所在的相册都核对过，和原片一样。", plain: false) }
                else { Fact("exclamationmark.triangle", "\(run.unmatched) 张的时间、地点、收藏或相册和原片不一样。这几张原片会留着。") }
                if run.done > run.mustKeep { Fact("checkmark", "\(run.done - run.mustKeep) 张原片放进了“待删除”，还没有删。", plain: false) }
            }
            keepRow
        }, bar: {
            if s.tray > 0 { Pill(.primary, "去处理原片") { model.leaveResult(); model.path.append(.tray) } }
            Pill(s.tray > 0 ? .plain : .primary, s.tray > 0 ? "以后再说" : "好") { model.leaveResult() }
        }, aside: { others })
    }
    private var donePart: some View {
        screen {
            if run.end == .noSpace {
                Banner(.warning, "exclamationmark.triangle", "手机空间满了，先停在这里", "转好了 \(run.done) 张。没转的原片都还在，腾出空间再接着转。")
            } else if run.failed == 0 {
                Banner(.plain, "pause", "停下了", "转好了 \(run.done) 张，还有 \(run.stopped) 张没转。没转的原片都还在。")
            } else {
                Banner(.warning, "exclamationmark.triangle", "转好了 \(run.done) 张，\(run.failed) 张没成", "没成的原片都还在相册里，没有放进“待删除”。")
            }
            if run.failed > 0 { FailList() }
            keepRow
        } bar: {
            if s.retryable > 0 { Pill(.primary, "把没成的再试一次") { model.retry() } }
            else if s.found > 0 { Pill(.primary, "接着转剩下的 \(s.found) 张") { model.leaveResult(); model.convert() } }
            if s.tray > 0 { Pill(s.retryable > 0 || s.found > 0 ? .plain : .primary, "先处理转好的 \(s.tray) 张") { model.leaveResult(); model.path.append(.tray) } } else { Pill(.plain, "以后再说") { model.leaveResult() } }
        }
    }
    private var doneFail: some View {
        screen {
            Empty(icon: "xmark.circle", title: run.failed == 1 ? "这张没转成" : "\(run.failed) 张都没转成", text: "原片都还在，一张没动。", danger: true)
            if run.end == .denied || run.failed > 20 {
                VStack(alignment: .leading, spacing: Gap.s2) {
                    Text("多半是这两种情况").style(.heading).accessibilityAddTraits(.isHeader)
                    Fact("info.circle", "相册权限被改了。去设置里把“照片”改回“所有照片”。"); Fact("info.circle", "手机空间刚好满了。清出一点再试。")
                }
            }
            FailList()
        } bar: { if s.retryable > 0 { Pill(.primary, "再试一次", icon: "arrow.clockwise") { model.retry() } }; Pill(.outline, "去设置看看") { settings() }; Pill(.plain, "以后再说") { model.leaveResult() } }
    }
    private var idle: some View {
        screen {
            Card {
                Tag(.success, s.failed == 0 && allSeen ? "都转好了" : "找到的都转完了", icon: "checkmark.circle")
                Figure(number: 0, after: "张等着转")
                if let t = s.lastScan { Caption("上次查：\(t.formatted(.relative(presentation: .named)))。") }
                if model.autoScan { Caption("有新的三星照片存进来会自动查。什么时候查由系统安排，不一定马上。") }
            }
            if s.failed > 0 { FailList() }
            unchecked
            unreadable
            keepRow
        } bar: { if s.retryable > 0 { Pill(.primary, "把没成的再试一次") { model.retry() } }; Pill(.outline, "现在查一遍", icon: "arrow.clockwise") { model.rescan() } }
    }
}

/// 没成的那几张：哪张、为什么、怎么办。
struct FailList: View {
    @Environment(AppModel.self) private var model
    @State private var items: [Item] = []
    var body: some View {
        // 先给前 50 张；再多也是同样几种原因
        Rows {
            ForEach(items.prefix(50)) { i in
                HStack(alignment: .top, spacing: Gap.s3) {
                    Thumb(id: i.id, side: 44)
                    VStack(alignment: .leading, spacing: Gap.s1) {
                        Text(verbatim: i.name).style(.numeric)
                        HStack(alignment: .firstTextBaseline, spacing: Gap.s1) { Icon("xmark.circle", scale: 0.85).foregroundStyle(Tint.danger); Text(why(i.fail)).style(.caption) }
                        if canRetry(i.fail) { Pill(.outline, "再试一次", icon: "arrow.clockwise", fill: false) { model.retry([i.id]) } }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }.padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3)
            }
            if items.count > 50 { Row(nil, Text("还有 \(items.count - 50) 张没列出来")) }
        }.task(id: model.snapshot.failed) { items = model.failures() }
    }
    private func canRetry(_ r: FailReason?) -> Bool { r != .damaged && r != .unsupported && r != .missing }
    private func why(_ r: FailReason?) -> LocalizedStringKey {
        switch r {
        case .icloud: "原图或以前转好的那张在 iCloud，没取下来，多半是网络断了。没有另存，免得存成两份。"
        case .wifi: "原图或以前转好的那张在 iCloud，现在没连 Wi‑Fi，没有用流量取。"
        case .unreadable: "原图这次没读出来。照片没动，可以再试。"
        case .damaged: "这张里会动的那段是坏的，转不了。照片本身没事，会照原样留着。"
        case .unsupported: "这张的格式比较少见，还转不了。照片会照原样留着。"
        case .space: "手机空间不够，没存进去。清出一点再试。"
        case .verify: "存进相册后取出来核对，对不上，所以不算转好。原片会留着。"
        case .recheck: "新照片已经在相册里，只是没能取回来核对，多半是网络断了，所以还不算转好。再试时先核对它，不会存成两份。"
        case .hidden: "现在只能看到部分照片，看不到这张，或者没法确认上次存没存进去。改成所有照片再试。"
        case .missing: "这张照片已经不在相册里了。"
        case .refused, nil: "新照片没能存进相册，系统拒绝了这一次。"
        }
    }
}

struct WelcomeView: View {
    @Environment(AppModel.self) private var model
    var body: some View {
        Page(top: { Satin(bleeds: true) { Text("照样").style(.display).accessibilityAddTraits(.isHeader); Text("三星的动态照片搬到 iPhone，照样会动。").style(.voice) } }, main: {
            HStack(alignment: .top, spacing: Gap.s2) {
                pane("搬过来：不会动", false); Icon("arrow.right").foregroundStyle(Tint.muted).padding(.top, 48); pane("转好：照样会动", true)
            }.accessibilityElement(children: .ignore).accessibilityLabel(Text("左边：搬到 iPhone 的三星动态照片不会动。右边：转好以后会动。"))
            Rows {
                Row("lock", Text("照片不离开这台手机"), Text("找和转都在手机上做"))
                Row("photo", Text("画面原样"), Text("拍摄时间、地点、HDR 都留着"))
                Row("checkmark.shield", Text("原片不会自己消失"), Text("删不删，每次都由你决定"))
            }
            Caption("下一步系统会问相册权限。选“允许完全访问”，才能找全，之后也才能帮你清原片。")
        }, bar: { Pill(.primary, "开始找照片") { Task { await model.askAccess() } } }, aside: { EmptyView() })
    }
    private func pane(_ t: LocalizedStringKey, _ live: Bool) -> some View {
        VStack(spacing: Gap.s1) {
            Drawn(seed: 3, moves: live).aspectRatio(4 / 3, contentMode: .fit).clipShape(RoundedRectangle(cornerRadius: Radius.sm)).overlay(alignment: .bottomLeading) { if live { LiveBadge() } }
            Text(t).style(.caption, Tint.muted).multilineTextAlignment(.center)
        }
    }
}

/// 挑着转：按月分组，默认全选，滚到哪载到哪。
struct PickView: View {
    @Environment(AppModel.self) private var model
    @State private var months: [(title: String, items: [Item])] = []
    @State private var off: Set<String> = []
    @State private var total = 0
    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 84), spacing: Gap.s2)], spacing: Gap.s2) {
                Section { } header: {
                    VStack(alignment: .leading, spacing: Gap.s2) {
                        Caption("默认全选。不想转的点一下去掉。")
                        Pill(.outline, off.count < total ? "全不选" : "全选", fill: false) { off = off.count < total ? Set(months.flatMap(\.items).map(\.id)) : [] }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }
                ForEach(months, id: \.title) { m in
                    Section {
                        ForEach(m.items) { i in cell(i) }
                    } header: { Text("\(m.title) · \(m.items.count) 张").style(.label).frame(maxWidth: .infinity, alignment: .leading).padding(.top, Gap.s3).accessibilityAddTraits(.isHeader) }
                }
            }.padding(Gap.s4).frame(maxWidth: 1040).frame(maxWidth: .infinity)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(alignment: .leading, spacing: Gap.s2) {
                Text("选了 \(total - off.count) 张，共 \(total) 张。").style(.caption, Tint.muted)
                Pill(.primary, "转这 \(total - off.count) 张") { model.convert(months.flatMap(\.items).map(\.id).filter { !off.contains($0) }) }.disabled(off.count == total)
            }.frame(maxWidth: 640).padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3).frame(maxWidth: .infinity).background(Tint.surface.ignoresSafeArea()).overlay(alignment: .top) { Tint.line.frame(height: 1) }
        }
        .background(Tint.surface.ignoresSafeArea()).navigationTitle("挑着转").navigationBarTitleDisplayMode(.inline)
        .task {
            let all = model.found(); total = all.count
            let groups = Dictionary(grouping: all) { $0.taken.map { Calendar.current.dateInterval(of: .month, for: $0)!.start } ?? .distantPast }
            months = groups.sorted { $0.key > $1.key }.map { (title: $0.key == .distantPast ? String(localized: "没有拍摄时间") : $0.key.formatted(.dateTime.year().month(.wide)), items: $0.value) }
        }
    }
    private func cell(_ i: Item) -> some View {
        let on = !off.contains(i.id)
        return Button { if on { off.insert(i.id) } else { off.remove(i.id) } } label: {
            Thumb(id: i.id).padding(on ? 3 : 0).overlay { if on { RoundedRectangle(cornerRadius: Radius.sm).strokeBorder(Tint.accent, lineWidth: 3) } }
                .overlay(alignment: .bottomTrailing) {
                    Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(on ? Tint.accentOn : .clear).frame(width: 24, height: 24)
                        .background(Circle().fill(on ? Tint.accent : Tint.raised)).overlay(Circle().strokeBorder(on ? Tint.accent : Tint.lineStrong, lineWidth: 1.5)).padding(6)
                }
        }.buttonStyle(.plain).accessibilityElement(children: .ignore).accessibilityLabel(Text(verbatim: i.taken?.formatted(date: .long, time: .shortened) ?? i.name)).accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { if on { off.insert(i.id) } else { off.remove(i.id) } }
    }
}
