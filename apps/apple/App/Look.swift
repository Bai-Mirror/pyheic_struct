import SwiftUI

/// 日或夜。第一次跟随系统；用户翻过面以后记住用户的。
@MainActor @Observable final class Look {
    private(set) var chosen: String? = UserDefaults.standard.string(forKey: "look")
    var scheme: ColorScheme? { chosen == "day" ? .light : chosen == "night" ? .dark : nil }
    #if DEBUG
    init(fixed: String? = nil) { if let fixed { chosen = fixed } }
    #endif

    /// 翻面：一条 22° 的斜边带着夜的那一面从左盖到右；翻回来是倒着放。减少动效时直接换。
    func flip(to night: Bool, still: Bool) {
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        let set = { self.chosen = night ? "night" : "day"; UserDefaults.standard.set(self.chosen, forKey: "look") }
        guard !still, let window, let old = window.snapshotView(afterScreenUpdates: false) else { set(); return }
        let w = window.bounds.width, h = window.bounds.height, lean = h * 0.404
        old.isUserInteractionEnabled = false; old.accessibilityElementsHidden = true
        window.addSubview(old)
        // 夜在斜线左边、日在右边。盖着的是旧的那一面，它的地盘越来越小
        func side(_ x: CGFloat) -> CGPath {
            let p = CGMutablePath()
            p.addLines(between: night ? [CGPoint(x: x, y: 0), CGPoint(x: w + lean, y: 0), CGPoint(x: w + lean, y: h), CGPoint(x: x - lean, y: h)]
                                      : [CGPoint(x: -lean, y: 0), CGPoint(x: x, y: 0), CGPoint(x: x - lean, y: h), CGPoint(x: -lean, y: h)])
            p.closeSubpath(); return p
        }
        let mask = CAShapeLayer(), from = night ? 0 : w + lean, to = night ? w + lean : 0
        mask.path = side(to); old.layer.mask = mask
        set()
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated { old.removeFromSuperview() } }
        let a = CABasicAnimation(keyPath: "path")
        a.fromValue = side(from); a.toValue = side(to); a.duration = 0.42; a.timingFunction = CAMediaTimingFunction(controlPoints: 0.6, 0, 0.4, 1)
        mask.add(a, forKey: nil)
        CATransaction.commit()
    }
}

/// 首页右上角的翻面开关：日、夜两个图标。
struct FlipSwitch: View {
    @Environment(Look.self) private var look
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var still
    var body: some View {
        let night = scheme == .dark
        Button { look.flip(to: !night, still: still) } label: {
            HStack(spacing: 0) { side("sun.max", on: !night); side("moon", on: night) }.padding(3)
                .background(Capsule().fill(Tint.sunken)).overlay(Capsule().strokeBorder(Tint.lineStrong, lineWidth: 1))
        }.buttonStyle(.plain).accessibilityElement(children: .ignore).accessibilityLabel(Text("翻面")).accessibilityValue(night ? Text("夜") : Text("日")).accessibilityAddTraits(.isToggle)
            .accessibilityAction { look.flip(to: !night, still: still) }
    }
    private func side(_ icon: String, on: Bool) -> some View {
        Image(systemName: icon).font(.system(size: 16)).foregroundStyle(on ? Tint.ink : Tint.muted).frame(width: 38, height: 38)
            .background { if on { Circle().fill(Tint.raised).overlay(Circle().strokeBorder(Tint.accentText, lineWidth: 1.5)) } }
    }
}
