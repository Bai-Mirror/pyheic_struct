import StillMovesEngine
import SwiftUI

struct SettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    var body: some View {
        Page {
            group("查照片") {
                toggle("自动查新照片", "有新照片存进来就查。什么时候查由系统安排，不一定马上。", Binding(get: { model.autoScan }, set: { model.setAuto($0) }))
                toggle("只用 Wi‑Fi 下载 iCloud 原图", "关掉以后会用流量，照片多的时候很费。", Binding(get: { model.wifiOnly }, set: { model.setWifiOnly($0) }))
            }
            group("权限") { Row("photo", Text("相册权限"), access) { if let u = URL(string: UIApplication.openSettingsURLString) { openURL(u) } } }
            group("支持的手机") {
                Row("iphone", Text("三星")) { Tag(.success, "已支持", icon: "checkmark.circle") }
                Row("iphone", Text("小米、华为")) { Tag(.outline, "即将支持") }
            }
            group("提问题") {
                Row("envelope", Text("写邮件"), Text(verbatim: Contact.email)) { if let u = Contact.mail(version) { openURL(u) { opened in noMail = !opened } } }
                Row("doc.on.doc", Text("拷贝邮箱地址"), copied ? Text("拷贝好了，粘贴到你常用的邮件里") : nil) { copyAddress() }
                Row("bubble.left", Text("GitHub 上提"), Text("用浏览器打开，要有 GitHub 账号")) { openURL(Contact.issues) }
            }
            group("关于") {
                Row("checkmark.shield", Text("隐私")) { model.path.append(.privacy) }
                Row("safari", Text("隐私政策"), Text("用浏览器打开")) { openURL(Contact.privacy) }
                Row("doc", Text("开源许可")) { model.path.append(.licenses) }
                Row("info.circle", Text("版本")) { Text(verbatim: version).style(.numeric, Tint.muted) }
            }
        } bar: { EmptyView() }
        .alert("邮件没有打开", isPresented: $noMail) {
            Button("拷贝地址") { copyAddress() }
            Button("好", role: .cancel) {}
        } message: { Text("这台手机可能没装邮件 App。地址是 \(Contact.email)，可以用别的方式写信。") }
        .navigationTitle("设置").navigationBarTitleDisplayMode(.inline)
    }
    @State private var copied = false
    @State private var noMail = false
    private func copyAddress() { UIPasteboard.general.string = Contact.email; copied = true; AccessibilityNotification.Announcement(String(localized: "拷贝好了")).post() }
    private var access: Text {
        switch model.snapshot.access { case .full: Text("所有照片。点这里去系统设置里改"); case .limited: Text("部分照片。点这里去系统设置里改"); default: Text("还没有。点这里去系统设置里改") }
    }
    private var version: String { let i = Bundle.main.infoDictionary; return "\(i?["CFBundleShortVersionString"] ?? "") (\(i?["CFBundleVersion"] ?? ""))" }
    private func group<C: View>(_ t: LocalizedStringKey, @ViewBuilder _ c: () -> C) -> some View {
        VStack(alignment: .leading, spacing: Gap.s2) { Text(t).style(.label, Tint.muted).padding(.horizontal, Gap.s1).accessibilityAddTraits(.isHeader); Rows { c() } }
    }
    private func toggle(_ t: LocalizedStringKey, _ hint: LocalizedStringKey, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { VStack(alignment: .leading, spacing: 0) { Text(t).style(.body); Text(hint).style(.caption, Tint.muted) } }.tint(Tint.accent).padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3)
    }
}
/// 对外的联系方式。都交给系统去开，App 自己不联网。
enum Contact {
    static let email = "stillmoves@nymiro.moe"
    static let issues = URL(string: "https://github.com/Bai-Mirror/pyheic_struct/issues")!
    static let privacy = URL(string: "https://stillmoves.nymiro.moe/privacy.html")!
    /// 主题只有 App 的名字和版本号，正文空着：照片和手机信息一概不带。
    static func mail(_ version: String) -> URL? {
        var c = URLComponents(); c.scheme = "mailto"; c.path = email
        c.queryItems = [URLQueryItem(name: "subject", value: String(localized: "照样") + " " + version)]
        return c.url
    }
}
struct PrivacyView: View {
    @Environment(\.openURL) private var openURL
    var body: some View {
        Page {
            Text("照片不离开这台手机").style(.title).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: Gap.s3) {
                Fact("lock", "找、转、对比，全在这台手机上做，不上传到任何地方。")
                Fact("checkmark.shield", "不收集任何数据，也没有统计。")
                Fact("icloud", "只有一种情况会联网：原图在 iCloud 时，由系统把它下载回来。那是你自己的 iCloud。")
                Fact("trash", "这个 App 自己从不删照片。删除要你点，系统还会再问一次。")
                Fact("doc", "转换用的核心是开源的，谁都可以检查它做了什么。")
            }
            Rows { Row("safari", Text("隐私政策全文"), Text("用浏览器打开")) { openURL(Contact.privacy) } }
        } bar: { EmptyView() }.navigationTitle("隐私").navigationBarTitleDisplayMode(.inline)
    }
}
struct LicensesView: View {
    private struct Piece: Decodable, Identifiable { var name: String, version: String, license: String, text: String; var id: String { name } }
    private var pieces: [Piece] { Bundle.main.url(forResource: "Licenses", withExtension: "json").flatMap { try? JSONDecoder().decode([Piece].self, from: Data(contentsOf: $0)) } ?? [] }
    @State private var open: Set<String> = []
    var body: some View {
        Page {
            Caption("用到的开源组件，点开是许可全文。")
            Rows {
                ForEach(pieces) { p in
                    DisclosureGroup(isExpanded: Binding(get: { open.contains(p.id) }, set: { if $0 { open.insert(p.id) } else { open.remove(p.id) } })) {
                        Text(verbatim: p.text).style(.caption, Tint.muted).frame(maxWidth: .infinity, alignment: .leading).padding(.top, Gap.s2).textSelection(.enabled)
                    } label: { VStack(alignment: .leading, spacing: 0) { Text(verbatim: p.name).style(.numeric); Text(verbatim: p.version.isEmpty ? p.license : "\(p.license) · \(p.version)").style(.caption, Tint.muted) }.multilineTextAlignment(.leading) }.tint(Tint.muted).padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3)
                }
            }
        } bar: { EmptyView() }.navigationTitle("开源许可").navigationBarTitleDisplayMode(.inline)
    }
}
