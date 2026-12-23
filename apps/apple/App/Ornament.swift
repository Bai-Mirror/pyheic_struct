import SwiftUI

/// 缎面加花边：一块布，里面只放字。日夜外形相同，只换料子。
struct Satin<C: View>: View {
    /// 一直铺到状态栏后面（字仍在安全区里）。
    var bleeds = false
    @ViewBuilder var content: C
    static var depth: CGFloat { 10 }
    var body: some View {
        VStack(alignment: .leading, spacing: Gap.s2) { content }.frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Gap.s4).padding(.top, Gap.s6).padding(.bottom, Gap.s5 + Satin.depth)
            .background { cloth.clipShape(Hem(corner: 0), style: FillStyle(eoFill: true)).overlay(HemLines()).padding(.top, bleeds ? -120 : 0).accessibilityHidden(true) }
    }
    private var cloth: some View {
        GeometryReader { g in
            // CSS 的 112 度：从左上往右下偏，光泽线的长度按角度算
            let a = 112 * Double.pi / 180, w = g.size.width, h = g.size.height, l = abs(w * sin(a)) + abs(h * cos(a)), dx = sin(a) * l / 2, dy = -cos(a) * l / 2
            LinearGradient(stops: [.init(color: Tint.satin1, location: 0), .init(color: Tint.satin3, location: 0.28), .init(color: Tint.satin2, location: 0.44), .init(color: Tint.satin1, location: 0.6), .init(color: Tint.satin4, location: 1)],
                           startPoint: UnitPoint(x: 0.5 - dx / w, y: 0.5 - dy / h), endPoint: UnitPoint(x: 0.5 + dx / w, y: 0.5 + dy / h))
        }
    }
}
private func scallops(_ w: CGFloat) -> (Int, CGFloat) { let n = max(1, Int((w / 20).rounded())); return (n, w / CGFloat(n)) }
struct Hem: Shape {
    var corner: CGFloat
    func path(in r: CGRect) -> Path {
        var p = Path(); let (n, s) = scallops(r.width), y = r.maxY - 10
        p.move(to: CGPoint(x: r.minX, y: y)); p.addLine(to: CGPoint(x: r.minX, y: r.minY + corner))
        if corner > 0 { p.addArc(center: CGPoint(x: r.minX + corner, y: r.minY + corner), radius: corner, startAngle: .degrees(180), endAngle: .degrees(270), clockwise: false) }
        p.addLine(to: CGPoint(x: r.maxX - corner, y: r.minY))
        if corner > 0 { p.addArc(center: CGPoint(x: r.maxX - corner, y: r.minY + corner), radius: corner, startAngle: .degrees(270), endAngle: .degrees(0), clockwise: false) }
        p.addLine(to: CGPoint(x: r.maxX, y: y))
        for i in (0..<n).reversed() { let x = r.minX + s * CGFloat(i); p.addCurve(to: CGPoint(x: x, y: y), control1: CGPoint(x: x + s, y: y + 13.3), control2: CGPoint(x: x, y: y + 13.3)) }
        p.closeSubpath()
        for i in 0..<n { p.addEllipse(in: CGRect(x: r.minX + s * (CGFloat(i) + 0.5) - 2, y: y - 2, width: 4, height: 4)) }
        return p
    }
}
private struct HemLines: View {
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        Canvas { c, size in
            let (n, s) = scallops(size.width), y = size.height - 10
            var edge = Path(), lace = Path()
            for i in 0..<n {
                let m = CGPoint(x: s * (CGFloat(i) + 0.5), y: y)
                edge.addEllipse(in: CGRect(x: m.x - 2.5, y: y - 2.5, width: 5, height: 5))
                for (r, first) in [(s / 2 - 0.5, true), (4.75, false), (7.25, false)] {
                    var a = Path(); a.addArc(center: m, radius: r, startAngle: .degrees(0), endAngle: .degrees(180), clockwise: false)
                    if first { edge.addPath(a) } else { lace.addPath(a) }
                }
            }
            c.stroke(edge, with: .color(Tint.lineStrong), lineWidth: 1)
            // 夜的一面多两道弧纹（黑蕾丝）；日的一面同样的位置是透明的
            c.stroke(lace, with: .color(scheme == .dark ? Tint.lineStrong : .clear), lineWidth: 1)
        }
    }
}

/// 丝带：标出“现在在这里”。
struct Ribbon: View {
    var body: some View {
        ZStack { HStack(spacing: 0) { Tint.ribbon; Tint.ribbonBack }; Tint.ribbonFold.frame(width: 1) }.frame(width: 12, height: 17).clipShape(Tails()).accessibilityHidden(true)
    }
    private struct Tails: Shape {
        func path(in r: CGRect) -> Path {
            let w = r.width, h = r.height
            return Path { p in p.addLines([.init(x: 0, y: 0), .init(x: w, y: 0), .init(x: w, y: h - 5), .init(x: w * 0.75, y: h - 11), .init(x: w / 2, y: h - 5), .init(x: w / 2, y: h), .init(x: w / 4, y: h - 6), .init(x: 0, y: h)]); p.closeSubpath() }
        }
    }
}

/// 三步：找照片、转实况、清原片。4 是全做完了。
struct Steps: View {
    var now: Int, boxed = false
    private var names: [LocalizedStringKey] { ["1 找照片", "2 转实况", "3 清原片"] }
    @Environment(\.dynamicTypeSize) private var type
    var body: some View {
        let layout = type.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(alignment: .top, spacing: 0))
        layout {
            ForEach(1..<4) { k in
                HStack(spacing: Gap.s1) {
                    if k < now { Image(systemName: "checkmark").font(.caption2.weight(.semibold)).foregroundStyle(Tint.success) }
                    Text(names[k - 1]).style(.label, k == now ? Tint.ink : Tint.muted)
                }.frame(maxWidth: .infinity).padding(.top, Gap.s5).padding(.bottom, Gap.s2).padding(.horizontal, Gap.s1)
                    .overlay(alignment: .top) { if k == now { Ribbon() } }
            }
        }
        .background(Tint.raised).modifier(Frame(boxed: boxed))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(now > 3 ? Text("三步都做完了") : Text("第 \(now) 步，共 3 步：") + Text(names[now - 1]))
    }
    private struct Frame: ViewModifier {
        var boxed: Bool
        func body(content: Content) -> some View {
            if boxed { content.clipShape(RoundedRectangle(cornerRadius: Radius.lg, style: .circular)).overlay(RoundedRectangle(cornerRadius: Radius.lg, style: .circular).strokeBorder(Tint.line, lineWidth: 1)) }
            else { content.overlay(alignment: .top) { Tint.line.frame(height: 1) }.overlay(alignment: .bottom) { Tint.line.frame(height: 1) } }
        }
    }
}

/// 程序画的照片：天、太阳、两层山、一只风筝。欢迎页和截图用，两面一样。
struct Drawn: View {
    var seed: Int, moves = false
    @Environment(\.accessibilityReduceMotion) private var still
    private static let palette: [[UInt32]] = [[0x58c3ff, 0xd9f4ff, 0xffd84a, 0x63d29a, 0x1f9f72, 0xff5d73], [0xff8f6b, 0xffe3a6, 0xfff6cf, 0xc47bd0, 0x6b3fb0, 0xffffff], [0x4f83ff, 0xbfd9ff, 0xffffff, 0x3fc4cf, 0x167f9c, 0xffb703],
                                               [0xff9ecb, 0xfff1c7, 0xff6f9f, 0x7fd3ae, 0x2f9c86, 0x3f5bf0], [0x7fe3bb, 0xedfff5, 0xffe45c, 0x5fa8f0, 0x3566d6, 0xff6464], [0x7d9bff, 0xffd0e6, 0xffffff, 0xff9d7a, 0xe3563f, 0x2a2f7a]]
    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30, paused: !moves || still)) { t in
            let k = moves && !still ? sin(t.date.timeIntervalSinceReferenceDate * .pi / 3) : 0
            Canvas { c, size in
                let p = Self.palette[abs(seed) % 6].map { h in Color(red: Double(h >> 16) / 255, green: Double(h >> 8 & 255) / 255, blue: Double(h & 255) / 255) }
                let s = max(size.width / 120, size.height / 90)
                c.translateBy(x: (size.width - 120 * s) / 2, y: (size.height - 90 * s) / 2); c.scaleBy(x: s, y: s)
                c.fill(Path(CGRect(x: 0, y: 0, width: 120, height: 90)), with: .linearGradient(Gradient(colors: [p[0], p[1]]), startPoint: .zero, endPoint: CGPoint(x: 0, y: 90)))
                c.fill(Path(ellipseIn: CGRect(x: 26, y: 12, width: 16, height: 16)), with: .color(p[2]))
                func hill(_ y: CGFloat, _ d: CGFloat) -> Path { Path { q in q.move(to: CGPoint(x: 0, y: y)); q.addQuadCurve(to: CGPoint(x: 60, y: y - d * 0.2), control: CGPoint(x: 30, y: y - d)); q.addQuadCurve(to: CGPoint(x: 120, y: y - d * 0.4), control: CGPoint(x: 90, y: y + d * 0.6)); q.addLine(to: CGPoint(x: 120, y: 90)); q.addLine(to: CGPoint(x: 0, y: 90)); q.closeSubpath() } }
                c.fill(hill(56, 16), with: .color(p[3])); c.fill(hill(70, 10), with: .color(p[4]))
                let x = 80 + 8 * k, y = 26 - 3.5 * k
                c.fill(Path { q in q.addLines([CGPoint(x: x, y: y - 9), CGPoint(x: x + 6, y: y), CGPoint(x: x, y: y + 11), CGPoint(x: x - 6, y: y)]); q.closeSubpath() }, with: .color(p[5]))
                c.stroke(Path { q in q.move(to: CGPoint(x: x, y: y + 11)); q.addQuadCurve(to: CGPoint(x: x, y: y + 20), control: CGPoint(x: x + 4, y: y + 16)); q.addQuadCurve(to: CGPoint(x: x, y: y + 28), control: CGPoint(x: x - 4, y: y + 24)) }, with: .color(p[5]), lineWidth: 1.2)
            }
        }
    }
}
struct LiveBadge: View { var body: some View { Image(systemName: "livephoto").font(.system(size: 14)).foregroundStyle(Tint.ink).frame(width: 24, height: 24).background(Circle().fill(Tint.raised)).padding(6).accessibilityHidden(true) } }
