import SwiftUI

@main struct MorphApp: App {
    @State private var page = Page(.shared)

    var body: some Scene {
        WindowGroup {
            // The tests open their own pages in this window.
            if ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil { Color.clear } else {
                Browser(page: page).task { _ = await Engine.shared.ready() } // so the first page doesn't wait
            }
        }
    }
}
