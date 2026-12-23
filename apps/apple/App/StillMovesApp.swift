import BackgroundTasks
import SwiftUI

@main struct StillMovesApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var look = Look()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            root.environment(look).preferredColorScheme(look.scheme)
        }
        .onChange(of: phase) { _, p in
            if p == .active { delegate.model.opened() }
            if p == .background { delegate.model.wentToBackground() }
        }
    }
    @ViewBuilder private var root: some View {
        #if DEBUG
        if let g = Gallery.fromLaunch { g } else { RootView().environment(delegate.model).task { await DebugSeed.run() }.task { await DebugSeed.editWhileChecking(delegate.model) } }
        #else
        RootView().environment(delegate.model)
        #endif
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    #if DEBUG
    lazy var model = AppModel(demo: Gallery.fromLaunch != nil)
    #else
    lazy var model = AppModel()
    #endif
    func application(_ application: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: AppModel.lookTask, using: .main) { task in
            MainActor.assumeIsolated { self.model.runInBackground(task) }
        }
        // 分段控件是系统的，只换成这套颜色
        let seg = UISegmentedControl.appearance()
        seg.selectedSegmentTintColor = UIColor(Tint.raised); seg.backgroundColor = UIColor(Tint.sunken)
        seg.setTitleTextAttributes([.foregroundColor: UIColor(Tint.muted)], for: .normal)
        seg.setTitleTextAttributes([.foregroundColor: UIColor(Tint.ink)], for: .selected)
        UINavigationBar.appearance().titleTextAttributes = [.foregroundColor: UIColor(Tint.ink)]
        return true
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model
    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.path) {
            HomeView()
                .navigationDestination(for: Route.self) { r in
                    switch r {
                    case .tray: TrayView()
                    case .compare(let start): CompareView(start: start)
                    case .mustKeep: MustKeepView()
                    case .pick: PickView()
                    case .reverse: ReverseView()
                    case .settings: SettingsView()
                    case .privacy: PrivacyView()
                    case .licenses: LicensesView()
                    }
                }
        }
        .tint(Tint.accentText)
    }
}
