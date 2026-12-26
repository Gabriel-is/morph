// What every page shares: the tracker rules and where sites keep their data.
import WebKit

@MainActor final class Engine {
    static let shared = Engine()

    /// Morph's own list, then the public ones. Each is compiled on its own, so
    /// an exception in one can't switch off another.
    static let floor = "tracker-floor-network"
    static let lists = [floor, "easylist-network", "easyprivacy-network", "easylist-cosmetic", "easyprivacy-cosmetic"]

    let content = WKUserContentController()
    let store: WKWebsiteDataStore
    let morphs: Morphs
    let library: Library
    private(set) var timings: [(list: String, compiled: Bool, ms: Int)] = []
    private(set) var missing: [String] = []
    private let rules: URL?
    private var starting: Task<Void, Never>?

    init(rules: URL? = Bundle.main.url(forResource: "Rules", withExtension: nil), store: WKWebsiteDataStore = .default(), home: URL = .applicationSupportDirectory) {
        (self.rules, self.store) = (rules, store)
        morphs = Morphs(home.appending(path: "Morph"))
        library = Library(bookmarks: home.appending(path: "Morph/bookmarks.json"), past: home.appending(path: "History"))
        content.add(Listener(), contentWorld: Morphs.world, name: "morph")
        content.add(Arrival(), contentWorld: .defaultClient, name: Arrival.name)
        load()
    }

    func load() {
        loadMorphs()
        library.load()
    }

    /// The kept morphs go on as a page starts, before anything is drawn.
    func loadMorphs() {
        morphs.load()
        content.removeAllUserScripts()
        content.addUserScript(Arrival.script)
        for js in [Listener.script, morphs.script] where !js.isEmpty {
            content.addUserScript(WKUserScript(source: js, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: Morphs.world))
        }
    }

    /// Loads the lists once; everyone who asks waits for the same work. False
    /// when the built-in list isn't on, and then no page may load; asking again
    /// tries again.
    func ready() async -> Bool {
        if starting == nil {
            starting = Task {
                let on = Set(timings.map(\.list))
                missing = []
                for name in Self.lists where !on.contains(name) {
                    do { try await add(name) } catch {
                        missing.append(name)
                        print("morph: \(name) isn't on: \(error)")
                    }
                }
                if missing.contains(Self.floor) { starting = nil }
            }
        }
        await starting?.value
        return timings.contains { $0.list == Self.floor }
    }

    private func add(_ name: String) async throws {
        guard let rules else { throw CocoaError(.fileNoSuchFile) }
        let began = ContinuousClock.now
        let data = try Data(contentsOf: rules.appending(path: "\(name).json"))
        // Compiled once per version of the list (about 3 s in all); WebKit
        // keeps the result.
        let id = "\(name)-\(data.count)-\(data.reduce(into: UInt64(5381)) { $0 = $0 &* 33 &+ UInt64($1) })"
        let kept = WKContentRuleListStore.default()!
        var list = try? await kept.contentRuleList(forIdentifier: id)
        let compiled = list == nil
        if compiled {
            list = try await kept.compileContentRuleList(forIdentifier: id, encodedContentRuleList: String(decoding: data, as: UTF8.self))
            // Earlier versions of this list are of no more use.
            for old in await kept.availableIdentifiers() ?? [] where old.hasPrefix("\(name)-") && old != id {
                try? await kept.removeContentRuleList(forIdentifier: old)
            }
        }
        content.add(list!)
        timings.append((name, compiled, Int((ContinuousClock.now - began) / .milliseconds(1))))
    }

    /// A window another page opens has to be made from what WebKit gives for it,
    /// a copy of that page's settings: same rules, same store.
    func webView(_ window: WKWebViewConfiguration? = nil) -> WKWebView {
        let c = window ?? WKWebViewConfiguration()
        if window == nil {
            c.userContentController = content
            c.websiteDataStore = store
            c.allowsInlineMediaPlayback = true
        }
        let w = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 700), configuration: c)
        w.allowsBackForwardNavigationGestures = true
        #if DEBUG
            w.isInspectable = true
        #endif
        return w
    }
}

/// Hears from lens.js, in a script world pages can't reach, that a page began
/// or stopped being remixed.
private final class Listener: NSObject, WKScriptMessageHandler {
    static let script = "(globalThis.__morphSays ??= { n: 0 }).wake = () => webkit.messageHandlers.morph.postMessage(0)"
    func userContentController(_: WKUserContentController, didReceive m: WKScriptMessage) { (m.webView?.navigationDelegate as? Page)?.lookAgain() }
}

/// Every page says its own address before any of its scripts run, from a script
/// world it can't reach. WebKit's `url` and Back list can both already be at
/// another page that never came.
private final class Arrival: NSObject, WKScriptMessageHandler {
    static let name = "arrival"
    static let script = WKUserScript(source: "webkit.messageHandlers.\(name).postMessage(location.href)", injectionTime: .atDocumentStart, forMainFrameOnly: true, in: .defaultClient)
    func userContentController(_: WKUserContentController, didReceive m: WKScriptMessage) {
        if let s = m.body as? String, let u = URL(string: s) { (m.webView?.navigationDelegate as? Page)?.arrived(at: u) }
    }
}
