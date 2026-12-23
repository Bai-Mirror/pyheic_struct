import SwiftUI

/// 一屏的骨架，只看可用宽度：
/// 窄于 600 单栏，主操作贴底；600 起两栏，主操作跟在内容后面。相对顺序不变。
/// 字放得特别大时主操作也跟在内容后面，免得贴底那条占掉半个屏幕。
struct Page<Top: View, Main: View, Bar: View, Aside: View>: View {
    var header = false
    var steps: Int?
    var wideMain = false
    /// 贴底的一排是左右并排还是上下叠。
    var barInRow = false
    var note: LocalizedStringKey?
    /// 它一变就滚回最上面，免得提示条出现在看不见的地方。
    var watch: AnyHashable?
    @State private var place = ScrollPosition(edge: .top)
    @ViewBuilder var top: Top
    @ViewBuilder var main: Main
    @ViewBuilder var bar: Bar
    @ViewBuilder var aside: Aside
    @Environment(\.dynamicTypeSize) private var type
    @State private var width: CGFloat = 0

    private var hasBar: Bool { Bar.self != EmptyView.self }
    private var hasAside: Bool { Aside.self != EmptyView.self }

    var body: some View {
        let wide = width >= 600, sticky = !wide && !type.isAccessibilitySize
        let edge: CGFloat = width >= 1024 ? Gap.s6 : wide ? Gap.s5 : Gap.s4
        ScrollView {
            Group {
                if wide { wideBody(edge) } else {
                    VStack(spacing: 0) {
                        if header { HomeHeader().padding(.horizontal, Gap.s4) }
                        if let steps { Steps(now: steps).padding(.top, Gap.s2) }
                        top
                        VStack(alignment: .leading, spacing: Gap.s4) { main; aside }.padding(Gap.s4)
                        if !sticky, hasBar { barStack(false).padding([.horizontal, .bottom], Gap.s4) }
                    }
                }
            }.frame(maxWidth: .infinity)
        }
        .scrollPosition($place).onChange(of: watch) { withAnimation { place.scrollTo(edge: .top) } }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if sticky, hasBar {
                barStack(false).padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3).background(Tint.surface.ignoresSafeArea()).overlay(alignment: .top) { Tint.line.frame(height: 1) }
            }
        }
        .background(Tint.surface.ignoresSafeArea())
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .opacity(width == 0 ? 0 : 1)
    }

    private func wideBody(_ edge: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if header { HomeHeader() }
            if let steps { Steps(now: steps, boxed: true).padding(.top, Gap.s2) }
            top.clipShape(UnevenRoundedRectangle(topLeadingRadius: Radius.lg, topTrailingRadius: Radius.lg)).padding(.top, Top.self == EmptyView.self ? 0 : Gap.s4)
            let column = VStack(alignment: .leading, spacing: Gap.s5) { VStack(alignment: .leading, spacing: Gap.s4) { main }; if hasBar { barStack(true) } }
            if hasAside {
                Columns(gap: edge) { column; VStack(spacing: Gap.s4) { aside } }.padding(.top, Gap.s5)
            } else { column.padding(.top, Gap.s5) }
        }
        .frame(maxWidth: hasAside || wideMain ? 1040 - edge * 2 : 640).padding(.horizontal, edge).padding(.bottom, Gap.s6)
    }

    @ViewBuilder private func barStack(_ wide: Bool) -> some View {
        VStack(alignment: .leading, spacing: Gap.s2) {
            if let note { Text(note).style(.caption, Tint.muted) }
            if wide { ViewThatFits(in: .horizontal) { HStack(spacing: Gap.s2) { ForEach(subviews: Group { bar }) { $0.frame(minWidth: 180) } }.fixedSize(); VStack(spacing: Gap.s2) { bar } } }
            else if barInRow { ViewThatFits(in: .horizontal) { HStack(spacing: Gap.s2) { bar }; VStack(spacing: Gap.s2) { bar } } }
            else { VStack(spacing: Gap.s2) { bar } }
        }
    }
}
extension Page where Top == EmptyView {
    init(header: Bool = false, steps: Int? = nil, wideMain: Bool = false, barInRow: Bool = false, note: LocalizedStringKey? = nil, @ViewBuilder main: () -> Main, @ViewBuilder bar: () -> Bar, @ViewBuilder aside: () -> Aside) {
        self.init(header: header, steps: steps, wideMain: wideMain, barInRow: barInRow, note: note, top: { EmptyView() }, main: main, bar: bar, aside: aside)
    }
}
extension Page where Top == EmptyView, Aside == EmptyView {
    init(steps: Int? = nil, wideMain: Bool = false, barInRow: Bool = false, note: LocalizedStringKey? = nil, watch: AnyHashable? = nil, @ViewBuilder main: () -> Main, @ViewBuilder bar: () -> Bar) {
        self.init(steps: steps, wideMain: wideMain, barInRow: barInRow, note: note, watch: watch, top: { EmptyView() }, main: main, bar: bar, aside: { EmptyView() })
    }
}
/// 3 : 2 的两栏，顶对齐。
struct Columns: Layout {
    var gap: CGFloat
    private func widths(_ w: CGFloat) -> [CGFloat] { [(w - gap) * 0.6, (w - gap) * 0.4] }
    func sizeThatFits(proposal p: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = p.width ?? 700; return CGSize(width: w, height: zip(subviews, widths(w)).map { $0.sizeThatFits(ProposedViewSize(width: $1, height: nil)).height }.max() ?? 0)
    }
    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = b.minX
        for (v, w) in zip(subviews, widths(b.width)) { v.place(at: CGPoint(x: x, y: b.minY), proposal: ProposedViewSize(width: w, height: nil)); x += w + gap }
    }
}

/// 首页的抬头：大标题，右边翻面和设置。
struct HomeHeader: View {
    @Environment(AppModel.self) private var model
    var body: some View {
        HStack(spacing: Gap.s1) {
            Text("照样").style(.title).accessibilityAddTraits(.isHeader)
            Spacer(minLength: Gap.s2)
            FlipSwitch()
            Round(icon: "slider.horizontal.3", label: "设置") { model.path.append(.settings) }
        }.frame(minHeight: 52)
    }
}
