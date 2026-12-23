#if DEBUG
import CoreImage
import Photos

/// 只在调试版里：`SM_SEED=1` 时把模拟器里的合成照片摆成要测的样子（收藏、放进相册、改过）。
@MainActor enum DebugSeed {
    static func run() async {
        guard ProcessInfo.processInfo.environment["SM_SEED"] != nil else { return }
        guard await PHPhotoLibrary.requestAuthorization(for: .readWrite) == .authorized else { print("SEED no access"); return }
        func find(_ name: String) -> PHAsset? {
            var hit: PHAsset?
            PHAsset.fetchAssets(with: .image, options: nil).enumerateObjects { a, _, stop in if PHAssetResource.assetResources(for: a).contains(where: { $0.type == .photo && $0.originalFilename == name }) { hit = a; stop.pointee = true } }
            return hit
        }
        do {
            guard let a = find("20230831_174715.heic"), let b = find("20210503_184522.jpg"), let c = find("20230901_080102.heic") else { print("SEED photos missing"); return }
            try await PHPhotoLibrary.shared().performChanges {
                PHAssetChangeRequest(for: a).isFavorite = true
                PHAssetCollectionChangeRequest.creationRequestForAssetCollection(withTitle: "旅行").addAssets([a, b] as NSArray)
            }
            try await edit(c)
            print("SEED DONE")
        } catch { print("SEED", error) }
    }
    /// 给一张照片套个黑白滤镜，算“在相册里改过”。
    static func edit(_ c: PHAsset) async throws {
        struct Box: @unchecked Sendable { let input: PHContentEditingInput? }
        let box: Box = await withCheckedContinuation { k in c.requestContentEditingInput(with: nil) { i, _ in k.resume(returning: Box(input: i)) } }
        if let input = box.input, let url = input.fullSizeImageURL, let image = CIImage(contentsOf: url)?.oriented(forExifOrientation: input.fullSizeImageOrientation) {
            let out = PHContentEditingOutput(contentEditingInput: input)
            out.adjustmentData = PHAdjustmentData(formatIdentifier: "test", formatVersion: "1", data: Data("mono".utf8))
            try CIContext().writeJPEGRepresentation(of: image.applyingFilter("CIPhotoEffectMono"), to: out.renderedContentURL, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!)
            try await PHPhotoLibrary.shared().performChanges { PHAssetChangeRequest(for: c).contentEditingOutput = out }
        }
    }
    /// `SM_EDIT_ON_ASK=1`：盯着账本，删原片的核对一开始就去改掉名单里的第一张原片，看最后一眼拦不拦得住。
    static func editWhileChecking(_ model: AppModel) async {
        guard ProcessInfo.processInfo.environment["SM_EDIT_ON_ASK"] != nil else { return }
        while true {
            if case .checking(let n, _) = model.notice, n > 20, let first = model.trayItems.first, let a = asset(first.id) {
                do { try await edit(a); print("EDITED", first.name, "at", model.notice as Any) } catch { print("EDIT", error) }
                return
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
    }
}
#endif
