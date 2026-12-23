import Foundation

/// 每一种“没带过来”和提示的代号。界面对它逐个写文案，少写一个就编译不过；
/// 核心新增了代号而这里没有，单元测试会失败（它去读 stillmoves.h）。
public enum NoteKind: String, CaseIterable, Sendable {
    // 核心：结果里没有的
    case samsungSound = "samsung_sound", samsungDepth = "samsung_depth", samsungOther = "samsung_other", samsungEdit = "samsung_edit", samsungNote = "samsung_note"
    case makerNote = "maker_note"
    case movieLocation = "movie_location", movieTime = "movie_time", movieDevice = "movie_device", movieLens = "movie_lens", movieLayout = "movie_layout", movieTag = "movie_tag", movieTrack = "movie_track"
    case hdrIndex = "hdr_index"
    // 核心：提示
    case noCaptureTime = "no_capture_time", timeFromSamsungData = "time_from_samsung_data", hdrIndexCorrected = "hdr_index_corrected", androidMarkUnusual = "android_mark_unusual"
    // 引擎自己的
    case editedHere = "edited_here", notExact = "not_exact"
    case detailTime = "detail_time", detailPlace = "detail_place", detailFavorite = "detail_favorite", detailAlbum = "detail_album"

    public var isHint: Bool { [.noCaptureTime, .timeFromSamsungData, .hdrIndexCorrected, .androidMarkUnusual].contains(self) }
}

/// 防连点：换到下一张以后，按钮还在原处，这一小段时间里的点击不算；接着点就接着顺延，停手以后才重新算数。
public struct TapGuard: Sendable, Equatable {
    public var pause: TimeInterval
    private var until = -TimeInterval.infinity
    public init(pause: TimeInterval = 0.8) { self.pause = pause }
    /// 画面刚换。
    public mutating func hold(at now: TimeInterval) { until = now + pause }
    /// 这一下算不算数。
    public mutating func accept(at now: TimeInterval) -> Bool {
        guard now < until else { return true }
        hold(at: now); return false
    }
}
