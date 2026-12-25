// Everything the web views share: tracker rules, kept morphs, one script world.
import Network
import WebKit

@MainActor final class Engine {
    /// Morph's script world. A page can't reach what runs here.
    static let world = WKContentWorld.world(name: "morph")
    static let lensJS = try! String(contentsOf: Bundle.main.url(forResource: "lens", withExtension: "js")!, encoding: .utf8)
    static let shared = Engine(profile: .documentsDirectory)

    let profile: URL
    /// Shared by every tab, so a change to it reaches them all.
    let content = WKUserContentController()
    var store = WKWebsiteDataStore.default()
    private(set) var timings: [(list: String, compiled: Bool, ms: Int)] = []
    /// Set when the built-in tracker rules aren't on. No page loads then.
    private(set) var problem: String?

    init(profile: URL) { self.profile = profile }

    func start(blocking: Bool = true) async {
        if blocking {
            // Morph's own list on its own: an exception in one list can't
            // switch off another.
            for name in ["tracker-floor-network", "easylist-network", "easyprivacy-network", "easylist-cosmetic", "easyprivacy-cosmetic"] {
                do { try await add(name) } catch {
                    if name.hasPrefix("tracker-floor") { problem = "Tracker blocking didn't start: \(error.localizedDescription)" }
                    print("morph: \(name): \(error)")
                }
            }
        }
        reloadLenses()
    }

    private func add(_ name: String) async throws {
        guard let file = Bundle.main.url(forResource: name, withExtension: "json") else { throw CocoaError(.fileNoSuchFile) }
        let began = Date()
        let data = try Data(contentsOf: file)
        // Compiled once per version of the list; WebKit keeps the result.
        let id = "\(name)-\(data.count)-\(data.reduce(into: UInt64(5381)) { $0 = $0 &* 33 &+ UInt64($1) })"
        let rules = WKContentRuleListStore.default()!
        var list = try? await rules.contentRuleList(forIdentifier: id)
        let compiled = list == nil
        if list == nil { list = try await rules.compileContentRuleList(forIdentifier: id, encodedContentRuleList: String(decoding: data, as: UTF8.self)) }
        content.add(list!)
        timings.append((name, compiled, Int(Date().timeIntervalSince(began) * 1000)))
    }

    /// Kept morphs run before a page first draws, as on the Mac.
    func reloadLenses() {
        content.removeAllUserScripts()
        if let source = Lens.script(Lens.all(in: profile)) {
            content.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: Self.world))
        }
    }

    func webView() -> WKWebView {
        let c = WKWebViewConfiguration()
        c.userContentController = content
        c.websiteDataStore = store
        c.allowsInlineMediaPlayback = true
        let w = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 700), configuration: c)
        w.allowsBackForwardNavigationGestures = true
        w.isInspectable = true
        return w
    }
}
