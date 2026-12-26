import SwiftUI

/// Blocks while it works, so call it off the main thread.
func link(_ id: String, direct: String, relay: String, bytes: Int = 20_000_000) -> String {
    guard let p = morph_link_try(id, direct, relay, bytes) else { return "error nothing came back" }
    defer { morph_link_free(p) }
    return String(cString: p)
}

@main struct LinkApp: App { var body: some Scene { WindowGroup { Text(ProcessInfo.processInfo.environment["LINK_ID"].map { link($0, direct: "", relay: "") } ?? "Link") } } }
