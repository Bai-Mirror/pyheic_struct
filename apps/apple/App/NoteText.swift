import StillMovesEngine
import SwiftUI

extension Core.Note {
    /// 这一条给人看的话。不认识的代号照样写出来，不藏着。
    var text: String {
        guard let kind = NoteKind(rawValue: code) else { return String(localized: "其他：\(detail.isEmpty ? code : detail)") }
        switch kind {
        case .samsungSound: return String(localized: "会丢：另外录的一段声音")
        case .samsungDepth: return String(localized: "会丢：景深数据（以后改虚化要用）")
        case .samsungEdit: return String(localized: "会丢：三星相册里的修改记录，没法再改回修之前")
        case .samsungNote: return important ? String(localized: "会丢：三星记下的拍摄时间") : String(localized: "三星自己的小记录，比如水印文字、拍摄模式。不影响照片")
        case .samsungOther: return String(localized: "会丢：三星相机存的其他数据")
        case .makerNote: return String(localized: "会丢：相机厂商自己的拍摄数据")
        case .movieLocation, .movieTime, .movieDevice: return String(localized: "会丢：只写在视频里的时间、地点或手机型号")
        case .movieLens, .movieLayout: return String(localized: "视频里的镜头参数、显示尺寸这类小记录。不影响照片")
        case .movieTag, .movieTrack: return String(localized: "会丢：视频里附带的其他内容")
        case .hdrIndex: return String(localized: "原片的 HDR 记录有一处不对，新的里面改过了")
        case .noCaptureTime: return String(localized: "原来的照片里没写拍摄时间")
        case .timeFromSamsungData: return String(localized: "拍摄时间取自三星自己的记录")
        case .hdrIndexCorrected: return String(localized: "HDR 记录里有一处大小不对，已经改正")
        case .androidMarkUnusual: return String(localized: "这张自带的说明写法少见，安卓相册可能把它当成普通照片。那段视频还在文件里")
        case .editedHere: return String(localized: "原片在这台手机上修过；新的实况照片是没修过的样子")
        case .notExact: return String(localized: "相册存新照片时改动了文件，稳妥起见留着原片")
        case .detailTime: return String(localized: "新照片的拍摄时间和它不一样")
        case .detailPlace: return String(localized: "新照片的地点和它不一样")
        case .detailFavorite: return String(localized: "收藏没能带过去")
        case .detailAlbum: return String(localized: "没能放进原片所在的相册")
        }
    }
    /// 值得单独说一句的：重要的、提示，和不认识的。
    var worthSaying: Bool { important || NoteKind(rawValue: code)?.isHint ?? true }
}
extension Array where Element == Core.Note {
    /// 去掉重复的话。
    var lines: [String] { reduce(into: []) { if !$0.contains($1.text) { $0.append($1.text) } } }
}
