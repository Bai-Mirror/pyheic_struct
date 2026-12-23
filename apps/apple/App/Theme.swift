import SwiftUI

/// 两面的颜色，取自 design/system/tokens.json。浅色是日，深色是夜；几何不随它变。
enum Tint {
    private static func pair(_ day: UInt32, _ night: UInt32) -> Color {
        Color(UIColor { t in
            let h = t.userInterfaceStyle == .dark ? night : day
            return UIColor(red: CGFloat(h >> 16 & 255) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: 1)
        })
    }
    static let surface = pair(0xedf1ff, 0x290610), raised = pair(0xffffff, 0x4a0e20), sunken = pair(0xd8e0fc, 0x110207)
    static let ink = pair(0x1e2356, 0xf5f0e1), muted = pair(0x414a9c, 0xe4c7bc)
    static let line = pair(0xcfd9f8, 0x7a243c), lineStrong = pair(0x6272d6, 0xd25f7f)
    static let accent = pair(0x4a3fc4, 0xd72440), accentOn = pair(0xffffff, 0xfff6ea), accentText = pair(0x4236b8, 0xff7b71), accentSoft = pair(0xe6e4fb, 0x6d0e27)
    static let success = pair(0x0b6f6a, 0xb7d17b), successSoft = pair(0xdaf3ee, 0x0f3b2c), successFill = pair(0x0f8f86, 0x9dbb5c)
    static let warning = pair(0x8a4b00, 0xf0bf5e), warningSoft = pair(0xfdf1da, 0x4a2a00), warningFill = pair(0xb56a00, 0xe3ac45)
    static let danger = pair(0xb3203a, 0xffa3c2), dangerSoft = pair(0xfde6ea, 0x5e1449), dangerFill = pair(0xc9283f, 0xff7fae)
    static let data = pair(0x5569d8, 0xc9b4f5), track = pair(0xdae2fd, 0x7a1b34)
    static let ribbon = pair(0x3046c8, 0xdc3049), ribbonBack = pair(0x7b52d6, 0xa3308a), ribbonFold = pair(0x1e2356, 0x110207)
    static let satin1 = pair(0xc8f1ef, 0x450b1b), satin2 = pair(0xf6fdff, 0x8e1c38), satin3 = pair(0xb0e2ef, 0x1e040b), satin4 = pair(0xc0cdff, 0x570f2c)
}

enum Gap { static let s1: CGFloat = 4, s2: CGFloat = 8, s3: CGFloat = 12, s4: CGFloat = 16, s5: CGFloat = 24, s6: CGFloat = 32, s7: CGFloat = 48 }
enum Radius { static let sm: CGFloat = 6, md: CGFloat = 12, lg: CGFloat = 20 }

/// 字阶。跟着系统字号放大；标题用宋体，没有宋体时退到正文字体。
enum Style {
    case display, title, voice, heading, body, label, caption, figure, numeric
    var size: CGFloat { switch self { case .display: 36; case .title: 22; case .figure: 28; case .voice, .heading: 18; case .body: 16; case .label, .numeric: 14; case .caption: 13 } }
    var line: CGFloat { switch self { case .display: 44; case .title, .voice: 30; case .figure: 36; case .heading, .body: 28; case .label, .caption, .numeric: 20 } }
    var follows: Font.TextStyle { switch self { case .display: .largeTitle; case .title, .figure: .title; case .voice, .heading: .headline; case .body: .body; case .label, .numeric: .subheadline; case .caption: .footnote } }
    func font(_ size: CGFloat) -> Font {
        switch self {
        case .display, .title, .voice: Style.serif.map { .custom($0, fixedSize: size) } ?? .system(size: size, weight: .semibold)
        case .heading, .figure: .system(size: size, weight: .bold)
        case .label: .system(size: size, weight: .medium)
        case .numeric: .system(size: size, weight: .medium, design: .monospaced)
        case .body, .caption: .system(size: size)
        }
    }
    static let serif: String? = ["STSongti-SC-Bold", "NotoSerifSC-SemiBold"].first { UIFont(name: $0, size: 12) != nil }
}
private struct Styled: ViewModifier {
    let style: Style
    @ScaledMetric var size: CGFloat
    init(_ s: Style) { style = s; _size = ScaledMetric(wrappedValue: s.size, relativeTo: s.follows) }
    func body(content: Content) -> some View {
        let line = size * style.line / style.size
        // 中文的行高约是字号的 1.4 倍，剩下的补成行距，上下各一半
        let extra = max(0, line - size * 1.4)
        content.font(style.font(size)).monospacedDigit().lineSpacing(extra).padding(.vertical, extra / 2)
            .fixedSize(horizontal: false, vertical: true)
    }
}
extension View {
    func style(_ s: Style, _ color: Color = Tint.ink) -> some View { modifier(Styled(s)).foregroundStyle(color) }
}

/// 图标，跟着字放大。
struct Icon: View {
    let name: String
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 17
    var scale: CGFloat = 1
    init(_ name: String, scale: CGFloat = 1) { self.name = name; self.scale = scale }
    var body: some View {
        Image(systemName: name).font(.system(size: size * scale, weight: .regular)).frame(width: 24 * scale * size / 17, height: 20 * scale * size / 17).accessibilityHidden(true)
    }
}

// MARK: 按钮

enum Kind { case primary, soft, outline, plain, danger }
struct PillStyle: ButtonStyle {
    var kind: Kind
    var fill = false
    @Environment(\.isEnabled) private var on
    func makeBody(configuration c: Configuration) -> some View {
        c.label.style(.label, ink).multilineTextAlignment(.center)
            .padding(.horizontal, Gap.s4).padding(.vertical, Gap.s2)
            .frame(minWidth: 44, maxWidth: fill ? .infinity : nil, minHeight: 44)
            .background(shape.fill(back(c.isPressed)))
            .overlay(shape.strokeBorder(border, lineWidth: 1))
            .shadow(color: kind == .primary && on ? Tint.accent.opacity(0.35) : .clear, radius: 8, y: 5)
            .contentShape(shape)
    }
    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: 22, style: .circular) }
    private var ink: Color { !on ? Tint.muted : kind == .primary ? Tint.accentOn : kind == .danger ? Tint.danger : Tint.ink }
    private func back(_ down: Bool) -> Color {
        if !on || down && kind != .primary { return Tint.sunken }
        switch kind { case .primary: return down ? Tint.accent.opacity(0.8) : Tint.accent; case .soft: return Tint.accentSoft; case .danger: return Tint.dangerSoft; case .outline, .plain: return .clear }
    }
    private var border: Color { !on ? Tint.line : kind == .outline ? Tint.lineStrong : kind == .danger ? Tint.danger : .clear }
}
struct Pill: View {
    var kind: Kind
    var title: LocalizedStringKey
    var icon: String?
    var fill = true
    var action: () -> Void
    init(_ kind: Kind, _ title: LocalizedStringKey, icon: String? = nil, fill: Bool = true, action: @escaping () -> Void) { self.kind = kind; self.title = title; self.icon = icon; self.fill = fill; self.action = action }
    var body: some View {
        Button(action: action) { HStack(spacing: Gap.s2) { if let icon { Icon(icon) }; Text(title) } }.buttonStyle(PillStyle(kind: kind, fill: fill))
    }
}
/// 只有图标的按钮。
struct Round: View {
    var icon: String, label: LocalizedStringKey, outlined = false, action: () -> Void
    var body: some View {
        Button(action: action) { Icon(icon).foregroundStyle(Tint.ink).frame(minWidth: 44, minHeight: 44).contentShape(Circle()) }
            .buttonStyle(.plain).overlay { if outlined { Circle().strokeBorder(Tint.lineStrong, lineWidth: 1) } }
            .accessibilityLabel(Text(label))
    }
}

// MARK: 面

struct Card<C: View>: View {
    @ViewBuilder var content: C
    var body: some View {
        VStack(alignment: .leading, spacing: Gap.s3) { content }.padding(Gap.s4).frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).fill(Tint.raised))
            .overlay(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).strokeBorder(Tint.line, lineWidth: 1))
    }
}
/// 缝线：离边 7 的一圈虚线，只给空状态和图框。
struct Stitched: ViewModifier {
    func body(content: Content) -> some View {
        content.background(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).fill(Tint.raised))
            .overlay(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).strokeBorder(Tint.line, lineWidth: 1))
            .overlay(RoundedRectangle(cornerRadius: Radius.lg - 7, style: .circular).stroke(Tint.lineStrong, style: StrokeStyle(lineWidth: 1, dash: [3, 3])).padding(7).accessibilityHidden(true))
    }
}
struct Empty: View {
    var icon: String, title: LocalizedStringKey, text: LocalizedStringKey, danger = false
    var body: some View {
        let inner = VStack(spacing: Gap.s3) {
            Icon(icon, scale: 1.6).foregroundStyle(danger ? Tint.danger : Tint.muted)
            Text(title).style(.heading).accessibilityAddTraits(.isHeader)
            Text(text).style(.label, Tint.muted).frame(maxWidth: 420)
        }.multilineTextAlignment(.center).padding(.horizontal, Gap.s5).padding(.vertical, Gap.s7).frame(maxWidth: .infinity)
        if danger {
            inner.background(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).fill(Tint.raised)).overlay(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).strokeBorder(Tint.line, lineWidth: 1))
        } else { inner.modifier(Stitched()) }
    }
}
/// 一组行，中间细线隔开。
struct Rows<C: View>: View {
    @ViewBuilder var content: C
    var body: some View {
        Group(subviews: content) { list in
            VStack(spacing: 0) {
                ForEach(list) { v in
                    if v.id != list.first?.id { Rectangle().fill(Tint.line).frame(height: 1) }
                    v
                }
            }
        }
        .background(Tint.raised).clipShape(RoundedRectangle(cornerRadius: Radius.lg, style: .circular))
        .overlay(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).strokeBorder(Tint.line, lineWidth: 1))
    }
}
struct Row<Trail: View>: View {
    var icon: String?
    var title: Text
    var meta: Text?
    var action: (() -> Void)?
    var trail: Trail
    @Environment(\.dynamicTypeSize) private var type
    init(_ icon: String?, _ title: Text, _ meta: Text? = nil, action: (() -> Void)? = nil, @ViewBuilder trail: () -> Trail) { self.icon = icon; self.title = title; self.meta = meta; self.action = action; self.trail = trail() }
    var body: some View {
        if let action { Button(action: action) { inner }.buttonStyle(RowStyle()) } else { inner.accessibilityElement(children: .combine) }
    }
    private var inner: some View {
        HStack(alignment: .firstTextBaseline, spacing: Gap.s3) {
            // 字特别大时省掉装饰用的图标，把宽度留给字
            if let icon, !(type.isAccessibilitySize && action != nil) { Icon(icon).foregroundStyle(Tint.muted) }
            let words = VStack(alignment: .leading, spacing: 0) { title.style(.body); if let meta { meta.style(.caption, Tint.muted) } }
            if type.isAccessibilitySize, action == nil {
                VStack(alignment: .leading, spacing: Gap.s1) { words; trail }.frame(maxWidth: .infinity, alignment: .leading)
            } else {
                words.frame(maxWidth: .infinity, alignment: .leading)
                trail
                if action != nil { Icon("chevron.right", scale: 0.85).foregroundStyle(Tint.muted) }
            }
        }.multilineTextAlignment(.leading).padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3).frame(minHeight: 56).contentShape(Rectangle())
    }
}
extension Row where Trail == EmptyView {
    init(_ icon: String?, _ title: Text, _ meta: Text? = nil, action: (() -> Void)? = nil) { self.init(icon, title, meta, action: action) { EmptyView() } }
}
struct RowStyle: ButtonStyle { func makeBody(configuration c: Configuration) -> some View { c.label.background(c.isPressed ? Tint.surface : .clear) } }

// MARK: 状态

enum Mood { case plain, success, warning, danger, outline
    var ink: Color { switch self { case .plain: Tint.ink; case .outline: Tint.muted; case .success: Tint.success; case .warning: Tint.warning; case .danger: Tint.danger } }
    var soft: Color { switch self { case .plain: Tint.sunken; case .outline: .clear; case .success: Tint.successSoft; case .warning: Tint.warningSoft; case .danger: Tint.dangerSoft } }
    var line: Color { switch self { case .plain, .outline: Tint.lineStrong; case .success: Tint.successFill; case .warning: Tint.warningFill; case .danger: Tint.dangerFill } }
}
struct Tag: View {
    var mood: Mood, text: LocalizedStringKey, icon: String?
    init(_ mood: Mood, _ text: LocalizedStringKey, icon: String? = nil) { self.mood = mood; self.text = text; self.icon = icon }
    var body: some View {
        HStack(spacing: Gap.s1) { if let icon { Icon(icon, scale: 0.8) }; Text(text).style(.caption, mood.ink) }
            .foregroundStyle(mood.ink).padding(.horizontal, Gap.s2).padding(.vertical, 2)
            .background(RoundedRectangle(cornerRadius: Radius.md).fill(mood.soft))
            .overlay { if mood == .outline { RoundedRectangle(cornerRadius: Radius.md).strokeBorder(Tint.lineStrong, lineWidth: 1) } }
    }
}
struct Banner: View {
    var mood: Mood, icon: String, title: LocalizedStringKey, text: LocalizedStringKey
    init(_ mood: Mood, _ icon: String, _ title: LocalizedStringKey, _ text: LocalizedStringKey) { self.mood = mood; self.icon = icon; self.title = title; self.text = text }
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Gap.s3) {
            Icon(icon).foregroundStyle(mood == .plain ? Tint.muted : mood.ink)
            VStack(alignment: .leading, spacing: 0) { Text(title).style(.label); Text(text).style(.label).fontWeight(.regular) }.frame(maxWidth: .infinity, alignment: .leading)
        }.padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3)
            .background(RoundedRectangle(cornerRadius: Radius.md, style: .circular).fill(mood == .plain ? Tint.raised : mood.soft))
            .overlay(RoundedRectangle(cornerRadius: Radius.md, style: .circular).strokeBorder(mood.line, lineWidth: 1))
            .accessibilityElement(children: .combine)
    }
}
/// 一个大数字，前后各一句小字。读屏念成一句。
struct Figure: View {
    var before: LocalizedStringKey? = nil
    var number: Int, after: LocalizedStringKey
    var body: some View {
        Wrap(spacing: Gap.s2, lineSpacing: 0) {
            if let before { Text(before).style(.label, Tint.muted) }
            Text(number, format: .number).style(.figure)
            Text(after).style(.label, Tint.muted)
        }.accessibilityElement(children: .combine)
    }
}
struct Progress: View {
    var value: Double, text: LocalizedStringKey, mood = Mood.plain
    var body: some View {
        VStack(alignment: .leading, spacing: Gap.s2) {
            GeometryReader { g in
                ZStack(alignment: .leading) { Capsule().fill(Tint.track); Capsule().fill(mood == .warning ? Tint.warningFill : Tint.data).frame(width: max(0, min(1, value)) * g.size.width) }
            }.frame(height: 8)
            Text(text).style(.caption, Tint.muted)
        }.accessibilityElement(children: .ignore).accessibilityLabel(Text(text)).accessibilityAddTraits(.updatesFrequently)
    }
}
struct Busy: View {
    var text: LocalizedStringKey
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var turn = false
    var body: some View {
        HStack(spacing: Gap.s2) {
            Circle().trim(from: 0, to: 0.28).stroke(Tint.accentText, style: StrokeStyle(lineWidth: 2, lineCap: .round)).background(Circle().stroke(Tint.track, lineWidth: 2))
                .frame(width: 18, height: 18).rotationEffect(.degrees(turn && !still ? 360 : 0))
                .animation(still ? nil : .linear(duration: 0.84).repeatForever(autoreverses: false), value: turn)
                .onAppear { turn = true }.accessibilityHidden(true)
            Text(text).style(.label, Tint.muted).fontWeight(.regular)
        }
    }
}
struct Fact: View {
    var icon: String, text: LocalizedStringKey, plain = true
    init(_ icon: String, _ text: LocalizedStringKey, plain: Bool = true) { self.icon = icon; self.text = text; self.plain = plain }
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Gap.s2) { Icon(icon).foregroundStyle(plain ? Tint.muted : Tint.success); Text(text).style(.body) }.accessibilityElement(children: .combine)
    }
}
struct Numbered: View {
    var number: Int, text: LocalizedStringKey
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 28
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Gap.s3) {
            Text(number, format: .number).style(.label, Tint.accentText).frame(minWidth: size, minHeight: size).background(Circle().fill(Tint.accentSoft))
            Text(text).style(.body)
        }.accessibilityElement(children: .combine)
    }
}
struct Caption: View { var text: LocalizedStringKey; init(_ t: LocalizedStringKey) { text = t }; var body: some View { Text(text).style(.caption, Tint.muted).frame(maxWidth: .infinity, alignment: .leading) } }

/// 放不下就换行的一排。
struct Wrap: Layout {
    var spacing: CGFloat = 8, lineSpacing: CGFloat = 8
    private func rows(_ width: CGFloat, _ subviews: Subviews) -> [[(Int, CGSize)]] {
        var out: [[(Int, CGSize)]] = [], line: [(Int, CGSize)] = [], x: CGFloat = 0
        for (i, v) in subviews.enumerated() {
            var s = v.sizeThatFits(.unspecified)
            if s.width > width { s = v.sizeThatFits(ProposedViewSize(width: width, height: nil)) }
            if !line.isEmpty, x + s.width > width + 0.5 { out.append(line); line = []; x = 0 }
            line.append((i, s)); x += s.width + spacing
        }
        if !line.isEmpty { out.append(line) }
        return out
    }
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let r = rows(proposal.width ?? .infinity, subviews)
        let h = r.map { l in base(l, subviews) + l.map { $0.1.height - subviews[$0.0].dimensions(in: ProposedViewSize($0.1))[.lastTextBaseline] }.max()! }
        return CGSize(width: r.map { l in l.map(\.1.width).reduce(0, +) + spacing * CGFloat(l.count - 1) }.max() ?? 0, height: h.reduce(0, +) + lineSpacing * CGFloat(max(0, r.count - 1)))
    }
    private func base(_ l: [(Int, CGSize)], _ s: Subviews) -> CGFloat { l.map { s[$0.0].dimensions(in: ProposedViewSize($0.1))[.lastTextBaseline] }.max() ?? 0 }
    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = b.minY
        for l in rows(b.width, subviews) {
            var x = b.minX; let up = base(l, subviews); var down: CGFloat = 0
            for (i, s) in l {
                let d = subviews[i].dimensions(in: ProposedViewSize(s))[.lastTextBaseline]
                subviews[i].place(at: CGPoint(x: x, y: y + up - d), proposal: ProposedViewSize(s)); x += s.width + spacing; down = max(down, s.height - d)
            }
            y += up + down + lineSpacing
        }
    }
}
