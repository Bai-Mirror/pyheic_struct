import CoreGraphics
import Foundation
import ImageIO

/// 新旧两张比一比。每一项都是现查的，不是写死的。
public struct Comparison: Sendable, Equatable {
    public enum HDR: Sendable, Equatable { case kept, lost, never }
    public var samePicture: Bool
    public var sameTime: Bool
    public var samePlace: Bool
    /// 原片本来就没有地点。
    public var noPlace: Bool
    public var hdr: HDR
    public var oldBytes: Int64
    public var newBytes: Int64
    public init(samePicture: Bool, sameTime: Bool, samePlace: Bool, noPlace: Bool = false, hdr: HDR, oldBytes: Int64, newBytes: Int64) {
        self.samePicture = samePicture; self.sameTime = sameTime; self.samePlace = samePlace; self.noPlace = noPlace
        self.hdr = hdr; self.oldBytes = oldBytes; self.newBytes = newBytes
    }
}

extension Engine {
    /// 比不了（原图在 iCloud 又没网之类）返回 `nil`。
    public func compare(_ item: Item) async -> Comparison? {
        guard let id = item.newID, let a = try? await library.facts(item.id), let b = try? await library.facts(id) else { return nil }
        let dir = work.appendingPathComponent("compare-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let old = dir.appendingPathComponent("a"), new = dir.appendingPathComponent("b"), film = dir.appendingPathComponent("b.MOV")
        let n = device.network(), network = n.online && (!n.metered || !wifiOnly)
        do {
            try await library.copyOriginal(item.id, to: old, network: network)
            try await library.copyLivePhoto(id, still: new, video: film, network: network)
        } catch { return nil }
        let near = { (x: Double?, y: Double?) in x == nil && y == nil || x != nil && y != nil && abs(x! - y!) < 1e-5 }
        let h = (Picture.hasGainMap(old), Picture.hasGainMap(new))
        return Comparison(samePicture: a.width == b.width && a.height == b.height && Picture.same(old, new),
                          sameTime: a.taken == nil && b.taken == nil || a.taken != nil && b.taken != nil && abs(a.taken!.timeIntervalSince(b.taken!)) < 1,
                          samePlace: near(a.latitude, b.latitude) && near(a.longitude, b.longitude), noPlace: a.latitude == nil,
                          hdr: h.0 ? (h.1 ? .kept : .lost) : .never, oldBytes: Files.size(old), newBytes: Files.size(new) + Files.size(film))
    }
}

enum Picture {
    static func hasGainMap(_ file: URL) -> Bool {
        guard let s = CGImageSourceCreateWithURL(file as CFURL, nil) else { return false }
        return [kCGImageAuxiliaryDataTypeHDRGainMap, kCGImageAuxiliaryDataTypeISOGainMap].contains { CGImageSourceCopyAuxiliaryDataInfoAtIndex(s, 0, $0) != nil }
    }
    /// 解出来的画面逐个像素相同（缩到 512 再比，够看出任何差别，又不占内存）。
    static func same(_ a: URL, _ b: URL) -> Bool {
        guard let x = pixels(a), let y = pixels(b) else { return false }
        return x == y
    }
    private static func pixels(_ file: URL) -> Data? {
        let o = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 512, kCGImageSourceCreateThumbnailWithTransform: true] as CFDictionary
        guard let s = CGImageSourceCreateWithURL(file as CFURL, nil), let i = CGImageSourceCreateThumbnailAtIndex(s, 0, o),
              let c = CGContext(data: nil, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: i.width * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        c.draw(i, in: CGRect(x: 0, y: 0, width: i.width, height: i.height))
        return c.data.map { Data(bytes: $0, count: c.bytesPerRow * c.height) }
    }
}
