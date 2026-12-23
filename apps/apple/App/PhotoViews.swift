import Photos
import PhotosUI
import StillMovesEngine
import SwiftUI

private struct DemoKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues { var demo: Bool { get { self[DemoKey.self] } set { self[DemoKey.self] = newValue } } }
/// 截图用的假照片编号是 "demo-数字"。
func demoSeed(_ id: String) -> Int { Int(id.split(separator: "-").last ?? "0") ?? 0 }

func asset(_ id: String) -> PHAsset? { PHAsset.fetchAssets(withLocalIdentifiers: [id], options: nil).firstObject }

/// 方的缩略图，只向系统要小图。
struct Thumb: View {
    var id: String
    var side: CGFloat?
    @Environment(\.demo) private var demo
    @Environment(\.displayScale) private var scale
    @State private var image: UIImage?
    var body: some View {
        Color.clear.aspectRatio(1, contentMode: .fit).frame(width: side, height: side)
            .overlay {
                if demo { Drawn(seed: demoSeed(id)) } else if let image { Image(uiImage: image).resizable().scaledToFill() } else { Tint.sunken }
            }
            .clipShape(RoundedRectangle(cornerRadius: Radius.sm)).contentShape(Rectangle()).accessibilityHidden(true)
            .task(id: id) {
                guard !demo, let a = asset(id) else { return }
                let px = (side ?? 120) * scale, o = PHImageRequestOptions()
                o.deliveryMode = .opportunistic; o.resizeMode = .fast; o.isNetworkAccessAllowed = false
                for await i in images(a, CGSize(width: px, height: px), .aspectFill, o) { image = i }
            }
    }
}
@MainActor func images(_ a: PHAsset, _ size: CGSize, _ mode: PHImageContentMode, _ o: PHImageRequestOptions) -> AsyncStream<UIImage> {
    AsyncStream { c in
        let r = PHImageManager.default().requestImage(for: a, targetSize: size, contentMode: mode, options: o) { i, info in
            if let i { c.yield(i) }
            if (info?[PHImageResultIsDegradedKey] as? Bool) != true { c.finish() }
        }
        c.onTermination = { _ in PHImageManager.default().cancelImageRequest(r) }
    }
}

/// 带缝线的图框，里面是原片（不动）或新的实况照片（自己会动）。
struct Framed: View {
    var id: String
    var live: Bool
    var ratio: CGFloat
    var caption: LocalizedStringKey
    var alt: LocalizedStringKey
    @Environment(\.demo) private var demo
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var image: UIImage?
    var body: some View {
        VStack(spacing: Gap.s2) {
            Color.clear.aspectRatio(ratio, contentMode: .fit).frame(maxHeight: 440)
                .overlay {
                    if demo { Drawn(seed: demoSeed(id), moves: live) }
                    else if live { LivePhoto(id: id, plays: !still) }
                    else if let image { Image(uiImage: image).resizable().scaledToFit() } else { Tint.sunken }
                }
                .clipShape(RoundedRectangle(cornerRadius: Radius.sm))
                .overlay(alignment: .bottomLeading) { if live { LiveBadge() } }
                .accessibilityElement(children: .ignore).accessibilityLabel(Text(alt)).accessibilityAddTraits(.isImage)
            Text(caption).style(.caption, Tint.muted).multilineTextAlignment(.center)
        }.padding(14).modifier(Stitched())
            .task(id: id) {
                guard !demo, !live, let a = asset(id) else { return }
                let o = PHImageRequestOptions(); o.deliveryMode = .opportunistic; o.isNetworkAccessAllowed = true
                for await i in images(a, CGSize(width: 1200, height: 1200), .aspectFit, o) { image = i }
            }
    }
}
/// 系统的实况照片视图：按住会动；没开“减少动效”时自己一直动。
struct LivePhoto: UIViewRepresentable {
    var id: String, plays: Bool
    func makeUIView(context: Context) -> PHLivePhotoView { let v = PHLivePhotoView(); v.contentMode = .scaleAspectFit; v.delegate = context.coordinator; v.isMuted = true; return v }
    func updateUIView(_ v: PHLivePhotoView, context: Context) {
        let c = context.coordinator
        c.plays = plays
        guard c.id != id else { if !plays { v.stopPlayback() }; return }
        c.id = id; v.livePhoto = nil
        guard let a = asset(id) else { return }
        let o = PHLivePhotoRequestOptions(); o.deliveryMode = .highQualityFormat; o.isNetworkAccessAllowed = true
        PHImageManager.default().requestLivePhoto(for: a, targetSize: CGSize(width: 1200, height: 1200), contentMode: .aspectFit, options: o) { [id] p, _ in
            guard c.id == id, let p else { return }
            v.livePhoto = p
            if c.plays { v.startPlayback(with: .full) }
        }
    }
    func sizeThatFits(_ p: ProposedViewSize, uiView: PHLivePhotoView, context: Context) -> CGSize? { p.replacingUnspecifiedDimensions() }
    func makeCoordinator() -> Loop { Loop() }
    final class Loop: NSObject, PHLivePhotoViewDelegate {
        var id: String?, plays = false
        func livePhotoView(_ v: PHLivePhotoView, didEndPlaybackWith style: PHLivePhotoViewPlaybackStyle) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self, weak v] in if self?.plays == true, v?.window != nil { v?.startPlayback(with: .full) } }
        }
    }
}
func bytesText(_ n: Int64) -> String { n.formatted(.byteCount(style: .file)) }
