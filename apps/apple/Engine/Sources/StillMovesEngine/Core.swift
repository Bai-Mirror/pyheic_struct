import CStillMoves
import Foundation

/// 转换核心（Rust）的薄包装。只做类型转换，不加判断。
public enum Core {
    public struct Failure: Error, Codable, Sendable, Equatable {
        public var code: String
        public var message: String
        public init(code: String, message: String) { self.code = code; self.message = message }
    }
    public struct Span: Codable, Sendable, Equatable { public var offset: UInt64; public var length: UInt64 }

    public struct Info: Decodable, Sendable, Equatable {
        public var kind: String
        public var container: String
        public var make: String?
        public var video: Span?
        public var still_time_us: UInt64?
        public var content_id: String?
        public var issue: Failure?
        /// 里面有一段视频，能拿去转。
        public var hasClip: Bool { kind.hasPrefix("samsung_") || kind.hasPrefix("android_") }
        /// 三星拍的。没写品牌、但有三星尾部的也算；写着别的牌子的一律不算。
        public var isSamsung: Bool {
            let m = (make ?? "").trimmingCharacters(in: .whitespacesAndNewlines.union(.controlCharacters))
            return m.isEmpty ? kind.hasPrefix("samsung_") || kind == "damaged" : m.lowercased().contains("samsung")
        }
    }
    public struct Video: Decodable, Sendable, Equatable {
        public var duration_us: UInt64
        public var still_time_us: UInt64?
        public var content_id: String?
    }
    public struct Note: Codable, Sendable, Equatable, Hashable {
        public var code: String
        public var detail: String
        public var important: Bool
        public init(code: String, detail: String, important: Bool) { self.code = code; self.detail = detail; self.important = important }
    }
    public struct Conversion: Decodable, Sendable, Equatable {
        public var result: String
        public var content_id: String?
        public var still_time_us: UInt64?
        public var keep_original: Bool
        public var dropped: [Note]
        public var hints: [Note]
    }

    static func call<T: Decodable>(_ type: T.Type, _ body: (UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>) -> Int32) throws -> T {
        var text: UnsafeMutablePointer<CChar>?
        let number = body(&text)
        defer { sm_free_text(text) }
        let data = text.map { Data(bytes: $0, count: strlen($0)) } ?? Data()
        guard number == 0 else {
            throw (try? JSONDecoder().decode(Failure.self, from: data)) ?? Failure(code: "internal", message: "error \(number)")
        }
        do { return try JSONDecoder().decode(T.self, from: data) } catch {
            throw Failure(code: "internal", message: "unreadable answer: \(error)")
        }
    }

    public static func inspect(_ file: URL) throws -> Info {
        try call(Info.self) { sm_inspect_file(file.path, $0) }
    }
    public static func inspectVideo(_ file: URL) throws -> Video {
        try call(Video.self) { sm_inspect_video_file(file.path, $0) }
    }
    public static func toIphone(photo: URL, still: URL, video: URL) throws -> Conversion {
        try call(Conversion.self) { sm_to_iphone_file(photo.path, still.path, video.path, nil, -1, $0) }
    }
    public static func toSamsung(still: URL, video: URL, out: URL, allowMismatch: Bool = false) throws -> Conversion {
        try call(Conversion.self) { sm_to_samsung_file(still.path, video.path, out.path, allowMismatch, -1, $0) }
    }
}
