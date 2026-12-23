import Foundation
import Network

/// 真的网络和剩余空间。
public final class SystemDevice: DeviceStatus, @unchecked Sendable {
    private let lock = NSLock(), monitor = NWPathMonitor()
    private var state = NetworkState(online: true, metered: false)
    /// 网络变了叫一声。
    public init(changed: @escaping @Sendable () -> Void = {}) {
        monitor.pathUpdateHandler = { [weak self] p in
            guard let self else { return }
            let s = NetworkState(online: p.status == .satisfied, metered: p.isExpensive || p.isConstrained)
            let new = self.lock.withLock { let d = self.state != s; self.state = s; return d }
            if new { changed() }
        }
        monitor.start(queue: DispatchQueue(label: "network"))
    }
    deinit { monitor.cancel() }
    public func network() -> NetworkState { lock.withLock { state } }
    public func freeBytes() -> Int64 {
        let home = URL(fileURLWithPath: NSHomeDirectory())
        return (try? home.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage ?? 0
    }
}
