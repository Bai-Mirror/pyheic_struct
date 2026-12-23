import Foundation

/// 反方向：一张实况照片的两个文件 → 一个三星动态照片文件。
public enum ToSamsung {
    public struct Made: Sendable, Equatable {
        public var file: URL
        public var bytes: Int64
        public var notes: [Core.Note]
    }
    /// `name` 用实况照片原来的名字；同名的自动编号，不覆盖。
    public static func make(still: URL, video: URL, name: String, folder: URL) throws -> Made {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let kind = try Core.inspect(still).container
        guard kind == "heic" || kind == "jpeg" else { throw Core.Failure(code: "unsupported", message: "not HEIC or JPEG") }
        let base = (name as NSString).deletingPathExtension.replacingOccurrences(of: "/", with: "_"), ext = kind == "jpeg" ? "jpg" : "heic"
        var out = folder.appendingPathComponent("\(base).\(ext)"), n = 2
        while FileManager.default.fileExists(atPath: out.path) { out = folder.appendingPathComponent("\(base) \(n).\(ext)"); n += 1 }
        let r: Core.Conversion
        do { r = try Core.toSamsung(still: still, video: video, out: out) } catch let e as Core.Failure where e.code == "pair_mismatch" || e.code == "pair_id_missing" {
            // 两个文件是系统作为同一张实况照片交出来的，编号对不上也确实是一对
            r = try Core.toSamsung(still: still, video: video, out: out, allowMismatch: true)
        }
        guard try Core.inspect(out).hasClip else { throw Core.Failure(code: "self_check", message: "no clip in the result") }
        return Made(file: out, bytes: Files.size(out), notes: r.dropped + r.hints)
    }
}
