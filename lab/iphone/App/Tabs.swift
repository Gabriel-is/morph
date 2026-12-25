// Tabs. One that isn't on screen can be unloaded: its page leaves memory, its
// back/forward history and scroll position stay.
import SwiftUI
import WebKit

@MainActor @Observable final class Tab: NSObject, Identifiable {
    let id: UUID
    var url: URL?
    var title = ""
    var progress = 1.0
    var canGoBack = false
    var remixed = false
    /// "Show original" was pressed and the morph can come back.
    var shelved = false
    var failed: String?
    private(set) var web: WKWebView?
    private var state: Data?
    private var watching: [NSKeyValueObservation] = []
    @ObservationIgnored private let engine: Engine
    @ObservationIgnored weak var tabs: Tabs?

    init(_ engine: Engine, id: UUID = UUID(), url: URL? = nil, title: String = "", state: Data? = nil) {
        (self.engine, self.id, self.url, self.title, self.state) = (engine, id, url, title, state)
    }

    /// The page, brought back if it was unloaded.
    @discardableResult func wake() -> WKWebView {
        if let web { return web }
        let w = engine.webView()
        w.navigationDelegate = self
        w.uiDelegate = self
        web = w
        watching = [
            w.observe(\.url) { [weak self] w, _ in MainActor.assumeIsolated { if let u = w.url { self?.url = u; self?.tabs?.save() } } },
            w.observe(\.title) { [weak self] w, _ in MainActor.assumeIsolated { if let t = w.title, !t.isEmpty { self?.title = t; self?.tabs?.save() } } },
            w.observe(\.estimatedProgress) { [weak self] w, _ in MainActor.assumeIsolated { self?.progress = w.estimatedProgress } },
            w.observe(\.canGoBack) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoBack = w.canGoBack } },
        ]
        if engine.problem != nil { return w } // no page without tracker blocking
        if let state { w.interactionState = state } else if let url { w.load(URLRequest(url: url)) }
        return w
    }

    func unload() {
        guard let web else { return }
        state = web.interactionState as? Data
        watching = []
        web.removeFromSuperview()
        self.web = nil
    }

    var saved: Data? { web.map { $0.interactionState as? Data } ?? state }

    func go(_ text: String) {
        let t = text.trimmingCharacters(in: .whitespaces)
        guard !t.isEmpty else { return }
        failed = nil
        let looksLikeAddress = t.contains("://") || (t.contains(".") && !t.contains(" ")) || t.hasPrefix("localhost")
        var search = URLComponents(string: "https://duckduckgo.com/")!
        search.queryItems = [URLQueryItem(name: "q", value: t)]
        let u = looksLikeAddress ? URL(string: t.contains("://") ? t : "https://\(t)") : search.url
        guard let u, ["http", "https"].contains(u.scheme?.lowercased()) else { return }
        url = u
        let w = wake()
        if engine.problem == nil { w.load(URLRequest(url: u)) }
    }

    // ---- Morphs ----

    func morph(_ look: Look) async {
        if let r = try? await web?.lens(["css": look.css, "changes": look.changes]), let e = r["error"] as? String { failed = e }
    }

    func showOriginal() async { shelved = true; try? await web?.lens(["remove": true, "shelve": true]) }
    func showMorph() async { shelved = false; try? await web?.lens(["again": true]) }

    /// Only the person's own tap calls this.
    func keep() async {
        guard let r = try? await web?.lens(["calls": true]), let site = r["site"] as? String, let calls = r["calls"] as? [[String: Any]], !site.isEmpty, !calls.isEmpty else { return }
        do { try Lens(site: site, calls: calls).save(in: engine.profile) } catch { failed = error.localizedDescription }
        engine.reloadLenses()
    }

    func forget() async {
        guard let u = web?.url, let host = u.host() else { return }
        Lens.forget(host + (u.port.map { ":\($0)" } ?? ""), in: engine.profile)
        engine.reloadLenses()
        try? await web?.lens(["remove": true])
        shelved = false
    }

    /// lens.js says when a page becomes, or stops being, remixed. The wait ends
    /// by itself when the page goes away.
    private func listen(_ w: WKWebView) {
        remixed = false
        shelved = false
        Task { [weak self] in
            var seen = 0
            let wait = "return new Promise((done) => { const s = (globalThis.__morphSays ??= { n: 0 }); const tell = () => { s.wake = null; done(s.n); }; if (s.n > seen) tell(); else s.wake = tell; })"
            while let n = try? await w.callAsyncJavaScript(wait, arguments: ["seen": seen], in: nil, contentWorld: Engine.world) as? Int {
                seen = n
                guard let self, self.web === w else { return }
                let on = try? await w.callAsyncJavaScript("return !!globalThis.__morphLens?.active", arguments: [:], in: nil, contentWorld: Engine.world) as? Bool
                self.remixed = on ?? false
            }
        }
    }
}

extension Tab: WKNavigationDelegate, WKUIDelegate {
    func webView(_ w: WKWebView, didCommit _: WKNavigation!) { failed = nil; listen(w) }
    func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError e: Error) {
        if (e as NSError).code != NSURLErrorCancelled { failed = e.localizedDescription }
    }
    /// The system ended the page to save memory: load it again.
    func webViewWebContentProcessDidTerminate(_ w: WKWebView) { w.reload() }
    func webView(_: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
        ["http", "https", "about", "blob", "data"].contains(a.request.url?.scheme ?? "") ? .allow : .cancel
    }
    func webView(_: WKWebView, createWebViewWith _: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures _: WKWindowFeatures) -> WKWebView? {
        if let u = a.request.url { tabs?.open(u) }
        return nil
    }
}

@MainActor @Observable final class Tabs {
    private(set) var all: [Tab] = []
    var current: UUID?
    @ObservationIgnored let engine: Engine
    /// Pages kept in memory at once; the least recently seen go first.
    @ObservationIgnored var awake = 4
    @ObservationIgnored private var recent: [UUID] = []
    @ObservationIgnored private var file: URL { engine.profile.appending(path: "morph-tabs-ios.json") }
    @ObservationIgnored private var saving = false

    private struct Saved: Codable { var id: UUID; var url: URL?; var title: String; var state: Data? }
    private struct Session: Codable { var tabs: [Saved]; var current: UUID? }

    init(_ engine: Engine) { self.engine = engine }

    var tab: Tab? { all.first { $0.id == current } }

    @discardableResult func open(_ url: URL? = nil) -> Tab {
        let t = Tab(engine, url: url)
        t.tabs = self
        all.append(t)
        show(t)
        return t
    }

    func show(_ t: Tab) {
        current = t.id
        if t.url != nil { t.wake() }
        recent.removeAll { $0 == t.id }
        recent.append(t.id)
        let keep = Set(recent.suffix(awake))
        for t in all where !keep.contains(t.id) { t.unload() }
        save()
    }

    func close(_ t: Tab) {
        t.unload()
        all.removeAll { $0.id == t.id }
        recent.removeAll { $0 == t.id }
        if let next = recent.last.flatMap({ id in all.first { $0.id == id } }) ?? all.last { show(next) } else { open() }
        save()
    }

    /// Soon, and once for many changes.
    func save() {
        guard !saving else { return }
        saving = true
        Task { try? await Task.sleep(for: .seconds(1)); saving = false; saveNow() }
    }

    func saveNow() {
        let s = Session(tabs: all.filter { $0.url != nil }.map { Saved(id: $0.id, url: $0.url, title: $0.title, state: $0.saved) }, current: current)
        try? JSONEncoder().encode(s).write(to: file, options: [.atomic, .completeFileProtection])
    }

    /// Last time's tabs. Only the one on screen loads.
    func restore() {
        if let d = try? Data(contentsOf: file), let s = try? JSONDecoder().decode(Session.self, from: d) {
            all = s.tabs.map { let t = Tab(engine, id: $0.id, url: $0.url, title: $0.title, state: $0.state); t.tabs = self; return t }
            recent = all.map(\.id)
            if let t = all.first(where: { $0.id == s.current }) ?? all.last { show(t) }
        }
        if all.isEmpty { open() }
    }
}
