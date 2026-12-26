import SwiftUI

@main struct MorphApp: App {
    /// The tests open their own pages in this window.
    private static let testing = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
    @State private var tabs = Tabs(file: testing ? nil : .applicationSupportDirectory.appending(path: "Morph/tabs"))
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            if Self.testing { Color.clear } else {
                Browser(tabs: tabs)
                    .task { _ = await Engine.shared.ready() } // so the first page doesn't wait
                    .onReceive(NotificationCenter.default.publisher(for: UIApplication.didReceiveMemoryWarningNotification)) { _ in tabs.rest(keeping: 1) }
            }
        }
        .onChange(of: phase, initial: true) { _, p in if p == .active { if !Self.testing { Engine.shared.loadMorphs(); tabs.restore() } } else { tabs.saveNow() } }
    }
}
