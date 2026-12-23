import PhotosUI
import StillMovesEngine
import SwiftUI
import UniformTypeIdentifiers

/// 发给三星手机：选实况照片 → 每张一个文件 → 分享或存到“文件”。不需要相册权限。
@MainActor @Observable final class ReverseModel {
    struct Picked: Identifiable, Equatable { var id = UUID(); var name: String; var still: URL?; var video: URL?; var bytes: Int64 = 0; var thumb: UIImage?; var seed = 0 }
    struct Made: Identifiable, Equatable { var id: UUID; var file: URL; var bytes: Int64; var thumb: UIImage?; var says: [String] = [] }
    var picked: [Picked] = []
    var made: [Made] = []
    var failed: [String] = []
    var loading = 0
    var working = false
    var saved = false
    var finished = false
    private let home = FileManager.default.temporaryDirectory.appendingPathComponent("samsung")

    func reset() { picked = []; made = []; failed = []; saved = false; finished = false; try? FileManager.default.removeItem(at: home) }

    func add(_ results: [PHPickerResult]) {
        for r in results {
            loading += 1
            let p = r.itemProvider, name = p.suggestedName ?? "", dir = home.appendingPathComponent(UUID().uuidString)
            Task {
                let pair = await Self.load(p, into: dir)
                loading -= 1
                guard let (s, v) = pair else { failed.append(name.isEmpty ? "IMG" : name); return }
                // 名字用相册里原来的，系统交出来的文件名是内部编号
                let shown = name.isEmpty ? s.lastPathComponent : (name as NSString).deletingPathExtension + "." + s.pathExtension
                let size = [s, v].reduce(Int64(0)) { $0 + Int64((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) }
                picked.append(Picked(name: shown, still: s, video: v, bytes: size, thumb: await UIImage(contentsOfFile: s.path)?.byPreparingThumbnail(ofSize: CGSize(width: 160, height: 160))))
            }
        }
    }
    /// 系统把一张实况照片交成一个文件夹，里面一张图、一段视频。只在回调里有效，先拷出来。
    private static func load(_ p: NSItemProvider, into dir: URL) async -> (URL, URL)? {
        await withCheckedContinuation { c in
            p.loadFileRepresentation(forTypeIdentifier: UTType.livePhotoBundle.identifier) { url, _ in
                guard let url else { c.resume(returning: nil); return }
                let f = FileManager.default
                try? f.createDirectory(at: dir, withIntermediateDirectories: true)
                var s: URL?, v: URL?
                for u in (try? f.contentsOfDirectory(at: url, includingPropertiesForKeys: nil)) ?? [] {
                    guard let t = UTType(filenameExtension: u.pathExtension) else { continue }
                    let to = dir.appendingPathComponent(u.lastPathComponent)
                    if t.conforms(to: .image), s == nil, (try? f.copyItem(at: u, to: to)) != nil { s = to }
                    if t.conforms(to: .movie), v == nil, (try? f.copyItem(at: u, to: to)) != nil { v = to }
                }
                if let s, let v { c.resume(returning: (s, v)) } else { c.resume(returning: nil) }
            }
        }
    }
    func convert() {
        guard !working else { return }
        working = true; failed = []
        let list = picked, out = home.appendingPathComponent("out")
        Task {
            try? FileManager.default.removeItem(at: out)
            var good: [Made] = []
            for p in list {
                guard let s = p.still, let v = p.video else { continue }
                let r = await Task.detached { try? ToSamsung.make(still: s, video: v, name: p.name, folder: out) }.value
                if let r { good.append(Made(id: p.id, file: r.file, bytes: r.bytes, thumb: p.thumb, says: r.notes.filter(\.worthSaying).lines)) } else { failed.append(p.name) }
            }
            made = good; working = false; finished = !good.isEmpty
        }
    }
}
extension UTType { static let livePhotoBundle = UTType("com.apple.live-photo-bundle") ?? .livePhoto }

struct ReverseView: View {
    @Environment(AppModel.self) private var model
    @State private var picking = false
    @State private var saving = false
    private var r: ReverseModel { model.reverse }

    var body: some View {
        Group {
            if r.finished { done } else if r.picked.isEmpty && r.loading == 0 { start } else { picked }
        }
        .navigationTitle("发给三星手机").navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $picking) { LivePicker { r.add($0) }.ignoresSafeArea() }
        .sheet(isPresented: $saving) { FileSaver(files: r.made.map(\.file)) { if $0 { r.saved = true } }.ignoresSafeArea() }
        .onDisappear { if model.path.isEmpty { r.reset() } }
    }
    private var testing: some View { Banner(.plain, "info.circle", "三星自带相册还没验证", "能不能在三星自带的相册里直接播，还没有确认。") }
    @ViewBuilder private var failures: some View {
        if !r.failed.isEmpty { Banner(.warning, "exclamationmark.triangle", "有 \(r.failed.count) 张没成", "没成的：\(r.failed.joined(separator: "、"))。原来的实况照片没有动，可以重新选一次。") }
    }
    private var start: some View {
        Page {
            failures
            Text("选几张实况照片，转成三星手机能认的动态照片。一张照片变成一个文件，在这台手机上转，不上传。").style(.body)
            VStack(alignment: .leading, spacing: Gap.s2) { Numbered(number: 1, text: "选实况照片"); Numbered(number: 2, text: "转成文件，很快"); Numbered(number: 3, text: "用不压缩的方式发过去，或者存到“文件”") }
            testing
            Wrap(spacing: Gap.s2, lineSpacing: Gap.s2) { Tag(.success, "三星", icon: "checkmark.circle"); Tag(.outline, "小米 · 即将支持"); Tag(.outline, "华为 · 即将支持") }
        } bar: { Pill(.primary, "选实况照片") { r.failed = []; picking = true } }
    }
    private var picked: some View {
        Page {
            failures
            if r.loading > 0 { Busy(text: "正在取照片") }
            if !r.picked.isEmpty {
                Text("选了 \(r.picked.count) 张实况照片").style(.heading).accessibilityAddTraits(.isHeader)
                Rows {
                    ForEach(r.picked) { p in
                        HStack(alignment: .center, spacing: Gap.s3) {
                            Small(image: p.thumb, seed: p.seed)
                            VStack(alignment: .leading, spacing: 0) { Text(verbatim: p.name).style(.numeric); Text("实况照片 · \(bytesText(p.bytes))").style(.caption, Tint.muted) }.frame(maxWidth: .infinity, alignment: .leading)
                            Round(icon: "xmark", label: "不要 \(p.name)") { r.picked.removeAll { $0.id == p.id } }
                        }.padding(.leading, Gap.s4).padding(.trailing, Gap.s2).padding(.vertical, Gap.s2)
                    }
                }
            }
        } bar: {
            Pill(.primary, r.working ? "正在转" : "转成 \(r.picked.count) 个文件") { r.convert() }.disabled(r.working || r.loading > 0 || r.picked.isEmpty)
            Pill(.plain, "再加几张", icon: "plus") { picking = true }.disabled(r.working)
        }
    }
    private var done: some View {
        Page {
            if r.saved { Banner(.success, "checkmark.circle", "存好了", "\(r.made.count) 个文件在你选的文件夹里。") }
            else { Banner(.success, "checkmark.circle", "\(r.made.count) 个文件好了", "每张实况照片变成了一个三星动态照片文件。原来的实况照片没有动。") }
            failures
            Rows {
                ForEach(r.made) { m in
                    HStack(spacing: Gap.s3) {
                        Small(image: m.thumb, seed: m.file.lastPathComponent.count)
                        VStack(alignment: .leading, spacing: 0) { Text(verbatim: m.file.lastPathComponent).style(.numeric); Text(verbatim: bytesText(m.bytes)).style(.caption, Tint.muted); ForEach(m.says, id: \.self) { Text(verbatim: $0).style(.caption, Tint.muted) } }.frame(maxWidth: .infinity, alignment: .leading)
                    }.padding(.horizontal, Gap.s4).padding(.vertical, Gap.s3).accessibilityElement(children: .combine)
                }
            }
            Card {
                Text("怎么发才不会坏").style(.heading).accessibilityAddTraits(.isHeader)
                Fact("checkmark.circle", "用原文件发：网盘、数据线、邮件附件都行。"); Fact("info.circle", "隔空投送发不到三星手机，换上面几种。"); Fact("exclamationmark.triangle", "别在聊天软件里当图片发，会动的那段会被丢掉。")
            }
            testing
        } bar: {
            ShareLink(items: r.made.map(\.file)) { HStack(spacing: Gap.s2) { Icon("square.and.arrow.up"); Text("分享") } }.buttonStyle(PillStyle(kind: .primary, fill: true))
            if r.saved { Pill(.outline, "再转几张") { r.reset() } } else { Pill(.outline, "存到“文件”", icon: "folder") { saving = true } }
        }
    }
}
private struct Small: View {
    var image: UIImage?, seed: Int
    @Environment(\.demo) private var demo
    var body: some View {
        Color.clear.frame(width: 44, height: 44).overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } else if demo { Drawn(seed: seed) } else { Tint.sunken } }.clipShape(RoundedRectangle(cornerRadius: Radius.sm)).contentShape(Rectangle()).accessibilityHidden(true)
    }
}
/// 系统的照片选择器，只列实况照片。
struct LivePicker: UIViewControllerRepresentable {
    var picked: ([PHPickerResult]) -> Void
    func makeUIViewController(context: Context) -> PHPickerViewController {
        var c = PHPickerConfiguration(); c.filter = .livePhotos; c.selectionLimit = 0; c.preferredAssetRepresentationMode = .current
        let v = PHPickerViewController(configuration: c); v.delegate = context.coordinator; return v
    }
    func updateUIViewController(_ v: PHPickerViewController, context: Context) {}
    func makeCoordinator() -> Back { Back(picked) }
    final class Back: NSObject, PHPickerViewControllerDelegate {
        let picked: ([PHPickerResult]) -> Void
        init(_ f: @escaping ([PHPickerResult]) -> Void) { picked = f }
        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) { picker.dismiss(animated: true); picked(results) }
    }
}
struct FileSaver: UIViewControllerRepresentable {
    var files: [URL], finished: (Bool) -> Void
    func makeUIViewController(context: Context) -> UIDocumentPickerViewController { let v = UIDocumentPickerViewController(forExporting: files, asCopy: true); v.delegate = context.coordinator; return v }
    func updateUIViewController(_ v: UIDocumentPickerViewController, context: Context) {}
    func makeCoordinator() -> Back { Back(finished) }
    final class Back: NSObject, UIDocumentPickerDelegate {
        let finished: (Bool) -> Void
        init(_ f: @escaping (Bool) -> Void) { finished = f }
        func documentPicker(_ c: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) { finished(!urls.isEmpty) }
        func documentPickerWasCancelled(_ c: UIDocumentPickerViewController) { finished(false) }
    }
}
