// One page, and what the bar needs to know about it.
import Observation
import WebKit

@MainActor @Observable class Page: NSObject {
    /// The address on screen, or the one that didn't open.
    private(set) var url: URL?
    private(set) var title = ""
    private(set) var loading = false
    private(set) var progress = 1.0
    private(set) var canGoBack = false
    private(set) var trouble: Trouble?
    private(set) var bar = Shrink()
    @ObservationIgnored let web: WKWebView
    @ObservationIgnored private let engine: Engine
    @ObservationIgnored private var watching: [NSKeyValueObservation] = []
    @ObservationIgnored private var stopped: ContinuousClock.Instant?
    /// The page that's really on screen. WebKit's own `url` changes as soon as a
    /// page asks for another one; a page could ask for your bank's address,
    /// never get an answer, and sit under the bank's name.
    @ObservationIgnored private var shown: URL?
    /// The load you asked for last. The bar already has its name.
    @ObservationIgnored private var asked: WKNavigation?

    init(_ engine: Engine) {
        self.engine = engine
        web = engine.webView()
        super.init()
        web.navigationDelegate = self
        web.uiDelegate = self
        watching = [
            // Only for a page that changes its own address (pushState). Any other
            // site's address waits for its page to arrive.
            web.observe(\.url) { [weak self] w, _ in MainActor.assumeIsolated { if let u = w.url { self?.moved(to: u) } } },
            web.observe(\.title) { [weak self] w, _ in MainActor.assumeIsolated { self?.title = w.title ?? "" } },
            web.observe(\.isLoading) { [weak self] w, _ in MainActor.assumeIsolated { self?.loading = w.isLoading } },
            web.observe(\.estimatedProgress) { [weak self] w, _ in MainActor.assumeIsolated { self?.progress = w.estimatedProgress } },
            web.observe(\.canGoBack) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoBack = w.canGoBack } },
            web.scrollView.observe(\.contentOffset) { [weak self] s, _ in
                MainActor.assumeIsolated {
                    // Only a finger moves the bar, not a page scrolling itself.
                    guard let self, s.isTracking || s.isDecelerating else { return }
                    var b = self.bar
                    b.scrolled(to: s.contentOffset.y, most: s.contentSize.height - s.bounds.height)
                    if b != self.bar { self.bar = b }
                }
            },
        ]
    }

    /// False if what was typed isn't something Morph opens.
    @discardableResult func go(_ typed: String) -> Bool {
        guard let u = Address.url(for: typed) else { return false }
        open(u)
        return true
    }

    func open(_ u: URL) {
        url = u
        trouble = nil
        bar = Shrink()
        Task {
            guard await engine.ready() else { trouble = .noBlocking; return }
            if url == u { asked = web.load(URLRequest(url: u)) } // unless another was asked for meanwhile
        }
    }

    func reload() {
        stopped = nil
        if trouble != nil || web.url == nil { if let url { open(url) } } else { web.reload() }
    }

    func stop() {
        web.stopLoading()
        if let shown { url = shown }
    }

    private func moved(to u: URL) {
        guard let s = shown, trouble == nil, u.scheme == s.scheme, u.host() == s.host(), u.port == s.port else { return }
        (shown, url) = (u, u)
    }

    /// From an error, the page before it is the one still loaded.
    func back() {
        if trouble != nil, let u = web.backForwardList.currentItem?.url, u != url {
            trouble = nil
            url = u
        } else {
            trouble = nil
            web.goBack()
        }
    }

    var hasBack: Bool { canGoBack || (trouble != nil && web.backForwardList.currentItem.map { $0.url != url } ?? false) }

    func showBar() { bar = Shrink() }
}

extension Page: WKNavigationDelegate, WKUIDelegate {
    func webView(_ w: WKWebView, didCommit _: WKNavigation!) {
        (shown, url) = (w.url, w.url)
        trouble = nil
        bar = Shrink()
    }

    func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) {
        guard let t = Trouble(e, asked: url) else {
            // Given up, or the page on screen went somewhere else instead: that
            // page is still here. Unless you've asked for another since.
            if n === asked || !w.isLoading, let shown { url = shown }
            return
        }
        // The bar keeps the address that failed, to fix or try again.
        if let u = (e as NSError).userInfo[NSURLErrorFailingURLErrorKey] as? URL { url = u }
        trouble = t
    }

    /// iOS ended the page, usually for memory. Once is normal; twice within a
    /// minute would go on for ever.
    func webViewWebContentProcessDidTerminate(_ w: WKWebView) {
        let now = ContinuousClock.now
        if let stopped, now - stopped < .seconds(60) {
            trouble = .crashed(Address.shown(url))
        } else {
            w.reload()
        }
        stopped = now
    }

    func webView(_: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
        ["http", "https", "about", "blob", "data"].contains(a.request.url?.scheme?.lowercased() ?? "") ? .allow : .cancel
    }

    /// There are no tabs yet: what would be a new window opens here.
    func webView(_ w: WKWebView, createWebViewWith _: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures _: WKWindowFeatures) -> WKWebView? {
        if let u = a.request.url, ["http", "https"].contains(u.scheme?.lowercased() ?? "") { w.load(a.request) }
        return nil
    }
}

/// When the bar is small: after scrolling down a little, until scrolling up.
struct Shrink: Equatable {
    private(set) var small = false
    private var turn = 0.0
    private var last = 0.0

    static func == (a: Shrink, b: Shrink) -> Bool { (a.small, a.turn, a.last) == (b.small, b.turn, b.last) }

    /// `most` is how far down the page goes. Beyond either end the page is only
    /// bouncing back.
    mutating func scrolled(to y: Double, most: Double) {
        let y = min(max(y, 0), max(most, 0))
        if (y > last) == small { turn = y } // still going the way that changes nothing
        last = y
        if y < 8 { small = false; turn = y } else if !small, y - turn > 40 { small = true; turn = y } else if small, turn - y > 40 { small = false; turn = y }
    }
}
