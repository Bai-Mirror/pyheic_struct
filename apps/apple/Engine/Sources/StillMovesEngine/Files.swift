import AVFoundation
import CryptoKit
import Foundation

/// 可能藏着一段视频的图片：HEIC 和 JPG，或者没有名字的。截图（PNG）之类不算。
enum PhotoName {
    static func matches(_ name: String) -> Bool { let e = (name as NSString).pathExtension.lowercased(); return e.isEmpty || ["heic", "heif", "jpg", "jpeg"].contains(e) }
}

/// 文件名粗筛：三星相机的名字是 `20230831_174715.heic`，后面可能带 `(0)`、`_副本` 之类。最终以打开文件为准。
public enum SamsungName {
    public static func matches(_ name: String) -> Bool {
        let c = Array(name.utf8)
        guard c.count >= 19 else { return false }
        for i in 0..<15 where i == 8 ? c[i] != UInt8(ascii: "_") : !(48...57).contains(c[i]) { return false }
        guard c[15] < 48 || c[15] > 57 else { return false }
        let number = { (r: Range<Int>) in c[r].reduce(0) { $0 * 10 + Int($1 - 48) } }
        guard (1990...2100).contains(number(0..<4)), (1...12).contains(number(4..<6)), (1...31).contains(number(6..<8)),
              number(9..<11) < 24, number(11..<13) < 60, number(13..<15) < 61 else { return false }
        return ["heic", "heif", "jpg", "jpeg"].contains((name as NSString).pathExtension.lowercased())
    }
}

enum Files {
    static func hash(_ file: URL) throws -> String {
        let h = try FileHandle(forReadingFrom: file)
        defer { try? h.close() }
        var sha = SHA256()
        while true {
            let more = try autoreleasepool { () -> Bool in
                guard let d = try h.read(upToCount: 1 << 20), !d.isEmpty else { return false }
                sha.update(data: d); return true
            }
            if !more { break }
        }
        return sha.finalize().map { String(format: "%02x", $0) }.joined()
    }
    static func size(_ file: URL) -> Int64 { Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) }

    /// 视频里真能读出几条画面轨、几条声音轨。
    static func tracks(_ movie: URL) async throws -> (video: Int, sound: Int, seconds: Double) {
        let a = AVURLAsset(url: movie)
        let (tracks, length) = try await a.load(.tracks, .duration)
        return (tracks.filter { $0.mediaType == .video }.count, tracks.filter { $0.mediaType == .audio }.count, length.seconds)
    }
}
