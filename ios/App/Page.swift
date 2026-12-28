// One tab's page, and what the bar needs to know about it. A page that's asleep
// has left memory; its address, scroll position and Back history stay.
import Observation
import WebKit

@MainActor @Observable class Page: NSObject {
    private(set) var id = UUID()
    /// The address on screen, or the one that didn't open.
    private(set) var url: URL?
    private(set) var title = ""
    private(set) var loading = false
    private(set) var progress = 1.0
    private(set) var canGoBack = false
    private(set) var trouble: Trouble?
    /// Trying an address again: the page before it stays out of sight, or it
    /// would sit there under that name.
    private(set) var covered = false
    private(set) var bar = Shrink()
    /// What morphs did to the page on screen.
    private(set) var morph = Morphed()
    /// Nil when blank or asleep.
    private(set) var web: WKWebView?
    @ObservationIgnored weak var tabs: Tabs?
    /// The page whose window this is.
    @ObservationIgnored private(set) weak var opener: Page?
    /// The two can talk. Most links that open a window don't allow it.
    @ObservationIgnored private(set) var talks = false
    /// Opened by a page, so it may close itself, even after that page is gone.
    @ObservationIgnored private var isWindow = false
    @ObservationIgnored let engine: Engine
    @ObservationIgnored private var watching: [NSKeyValueObservation] = []
    @ObservationIgnored private var stopped: ContinuousClock.Instant?
    /// The page that's really on screen. WebKit's own `url` changes as soon as a
    /// page asks for another one; a page could ask for your bank's address,
    /// never get an answer, and sit under the bank's name.
    @ObservationIgnored private var shown: URL?
    /// How many pages have arrived here.
    @ObservationIgnored private var arrivals = 0
    /// The load you asked for last. The bar already has its name.
    @ObservationIgnored private var asked: WKNavigation?
    /// An address that waits for the tracker rules. What the page on screen
    /// does meanwhile doesn't replace it.
    @ObservationIgnored private var waiting: UUID?
    /// What WebKit needs to bring the page back.
    @ObservationIgnored private var state: Data?
    /// A morph you hadn't kept, to put back on when the page returns.
    @ObservationIgnored private var worn: Morphed?
    @ObservationIgnored private var looks = 0
    /// Coming back from sleep isn't going there again.
    @ObservationIgnored private var waking = false
    /// The page on screen is in the history.
    @ObservationIgnored private var counted = false
    @ObservationIgnored private var peeking = false
    /// The page on screen is on its way elsewhere, maybe with a form.
    private struct Leaving { var sending: Bool, load: WKNavigation? = nil }
    @ObservationIgnored private var leaving: Leaving?
    @ObservationIgnored private weak var started: WKNavigation?
    /// The page in the Back list it's on its way to. WebKit may try a copy
    /// first, give up on that and start over, so this outlives a cancelled load.
    @ObservationIgnored private var step: (item: WKBackForwardListItem?, to: URL?)?
    /// You said a form may be sent again: this one, until it's on its way.
    private enum Resend: Equatable { case no, yes(URL?), sent }
    @ObservationIgnored private var resend = Resend.no
    @ObservationIgnored private var form: URL?
    /// Whose form that is. Steps of a checkout can all have the same address.
    @ObservationIgnored private var agreed: WKBackForwardListItem?
    /// The page in the Back list that arrived last, and the one that ended while
    /// a question was over it.
    @ObservationIgnored private var here: WKBackForwardListItem?
    @ObservationIgnored private var ended: WKBackForwardListItem?
    /// The page in the Back list whose form Morph asked about, unless it's the
    /// one on screen, and the last one you didn't want sent. WebKit's own idea of
    /// the current page won't do: on the way back to another site's form, that's
    /// the form, though its page never came.
    @ObservationIgnored private var questioned: WKBackForwardListItem?
    @ObservationIgnored private var declined: WKBackForwardListItem?

    init(_ engine: Engine) { self.engine = engine }

    func attach(_ w: WKWebView) {
        w.navigationDelegate = self
        w.uiDelegate = self
        web = w
        watching = [
            // For a page that changes its own address (pushState). It can also be
            // where the page is going, so only the page can say.
            w.observe(\.url) { [weak self] _, _ in MainActor.assumeIsolated { self?.ask() } },
            w.observe(\.title) { [weak self] w, _ in MainActor.assumeIsolated { self?.titled(w.title ?? "") } },
            w.observe(\.isLoading) { [weak self] w, _ in MainActor.assumeIsolated { self?.loading = w.isLoading } },
            w.observe(\.estimatedProgress) { [weak self] w, _ in MainActor.assumeIsolated { self?.progress = w.estimatedProgress } },
            w.observe(\.canGoBack) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoBack = w.canGoBack } },
            w.scrollView.observe(\.contentOffset) { [weak self] s, _ in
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
        (trouble, resend, waking, ended) = (nil, .no, false, nil)
        bar = Shrink()
        whenReady { $0.load(u) }
    }

    /// A page that was asleep gets its Back history back first. That loads the
    /// page it was on, so nothing more is needed if that's the one.
    private func load(_ u: URL) {
        if web == nil {
            let w = engine.webView()
            attach(w)
            if let state { w.interactionState = state }
            if w.backForwardList.currentItem?.url == u { waking = true; return }
        }
        asked = web?.load(URLRequest(url: u))
    }

    /// Nothing loads before the tracker rules are on. Another address asked
    /// for meanwhile takes this one's place.
    private func whenReady(_ go: @escaping (Page) -> Void) {
        let turn = UUID()
        waiting = turn
        Task {
            let on = await engine.ready()
            guard waiting == turn else { return }
            waiting = nil
            if on { go(self) } else { trouble = .noBlocking }
        }
    }

    /// The button in the bar. While Morph asks whether to send a form again, only
    /// "Send again" is a yes: a second tap here may just be an impatient one.
    func reloadTapped() { if !asking { reload() } }

    /// Also "Try again" and "Send again".
    func reload() {
        stopped = nil
        if case .sentForm = trouble {
            let (item, form) = (questioned, form)
            (trouble, questioned, declined, step, ended) = (nil, nil, nil, nil, nil)
            (resend, agreed) = (.yes(form), item ?? web?.backForwardList.currentItem)
            if let item { web?.go(to: item) } else { web?.reload() }
        } else if trouble != nil || web?.url == nil {
            covered = shown != nil
            if let url { open(url) }
        } else { web?.reload() }
    }

    func stop() {
        (waiting, resend, covered) = (nil, .no, false)
        web?.stopLoading()
        (leaving, step) = (nil, nil)
        if let shown, !failed { url = shown }
    }

    private func titled(_ t: String) {
        title = String(t.prefix(300))
        // Only the page knows which address this name is for: one that moves
        // on by itself changes both. At most a few times a second.
        guard naming == nil, web != nil else { return }
        naming = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            self?.naming = nil
            self?.ask()
        }
    }
    @ObservationIgnored private var naming: Task<Void, Never>?

    /// What the page at this address is called. While another loads, the bar is
    /// ahead of the name.
    func name(of u: URL) -> String { u == shown ? title : "" }

    // ---- Sleeping and waking ----

    struct Saved: Codable { var id: UUID; var url: URL; var title: String; var state: Data? }

    /// Nil for a page that can't come back: a blank one, or a window that only
    /// has what another page put in it. For something a page made itself, such
    /// as a picture to save, it's the page before.
    var saved: Saved? {
        let state = web.map { $0.interactionState as? Data } ?? state
        if let url, Self.lasts(url) { return Saved(id: id, url: url, title: title, state: state) }
        return web?.backForwardList.backList.last { Self.lasts($0.url) }.map { Saved(id: id, url: $0.url, title: $0.title ?? "", state: state) }
    }
    private static func lasts(_ u: URL) -> Bool { ["http", "https"].contains(u.scheme?.lowercased() ?? "") }

    func restore(_ s: Saved) { (id, url, title, state) = (s.id, s.url, s.title, s.state) }

    /// Not while it's sending a form: that would stop it halfway, and nobody
    /// could tell whether the order went through.
    var canSleep: Bool { leaving?.sending != true && url.map(Self.lasts) == true }

    func sleep() {
        guard canSleep else { return }
        waiting = nil
        guard let w = web, let s = saved else { return }
        // One that never loaded has nothing newer than what it woke up with.
        if shown != nil { state = s.state; rememberMorph() }
        leave(w)
    }

    /// Closed for good.
    func end() {
        (state, waiting, tabs) = (nil, nil, nil)
        if let web { leave(web) }
    }

    private func leave(_ w: WKWebView) {
        watching = []
        w.navigationDelegate = nil
        w.uiDelegate = nil
        w.stopLoading()
        w.removeFromSuperview()
        (web, shown, asked, opener, here, ended) = (nil, nil, nil, nil, nil, nil)
        arrivals += 1 // what it still answers doesn't count
        (loading, progress, bar, trouble) = (false, 1, Shrink(), nil)
        (morph, peeking) = (Morphed(), false)
        (resend, covered, questioned, declined) = (.no, false, nil, nil)
        (leaving, step, form, talks, isWindow, waking) = (nil, nil, nil, false, false, false)
    }

    func wake() {
        guard web == nil, waiting == nil, trouble == nil, let url else { return }
        whenReady { $0.load(url) }
    }

    /// WebKit loads a window itself, and only then can the two pages talk.
    /// Until something arrives, the page that opened it decides what's in it.
    func become(windowOf p: Page, _ c: WKWebViewConfiguration) -> WKWebView {
        let w = engine.webView(c)
        (opener, talks, isWindow) = (p, true, true)
        shown = URL(string: "about:blank")
        url = shown
        attach(w)
        return w
    }

    /// From an error, the page before it is the one still loaded. From the
    /// start of a window, back is the page that opened it.
    func back() {
        resend = .no
        if asking, let shown {
            // Not sent, and the page that was there still is.
            (trouble, declined, url, step) = (nil, questioned, shown, nil)
        } else if asking, let page = ended {
            // Not sent either, but that page has to be loaded again.
            (trouble, questioned, step, ended, url) = (nil, nil, nil, nil, page.url)
            web?.go(to: page)
        } else if trouble != nil, let u = under {
            trouble = nil
            url = u
        } else if canGoBack {
            if asking { declined = questioned }
            trouble = nil
            // Past a form you just declined, rather than asking for ever.
            let list = web?.backForwardList.backList ?? []
            if let declined, list.last === declined, let before = list.dropLast().last { web?.go(to: before) } else { web?.goBack() }
        } else if hasOpener { tabs?.close(self) }
    }

    var hasBack: Bool { canGoBack || (trouble != nil && under != nil) || (asking && (shown != nil || ended != nil)) || hasOpener }
    var asking: Bool { if case .sentForm = trouble { true } else { false } }
    /// The bar has the address that failed, whatever the page under it does.
    private var failed: Bool { trouble != nil && !asking }
    private var under: URL? { shown?.scheme == "about" || shown == url ? nil : shown }
    private var hasOpener: Bool { opener.map { o in tabs?.all.contains { $0 === o } ?? false } ?? false }

    func showBar() { bar = Shrink() }

    // ---- Morphs ----

    /// Runs lens.js on the page, in Morph's own script world.
    @discardableResult func lens(_ payload: [String: Any]) async -> [String: Any]? {
        try? await web?.callAsyncJavaScript("return (\(Morphs.js))(payload)", arguments: ["payload": payload], in: nil, contentWorld: Morphs.world) as? [String: Any]
    }

    /// Ask the page what it looks like now. Only the last answer counts.
    func lookAgain() {
        looks += 1
        let n = looks
        Task {
            guard let now = await lens(["state": true]).map(Morphed.init), n == looks else { return }
            morph = now
            if let w = worn, now.on || now.again || now.site != w.site { worn = nil }
        }
    }

    /// Adds a look. Returns why not, if it can't.
    /// The page itself checks that it's still the site this was meant for.
    func add(_ look: Look, on site: String) async -> String? {
        if let why = await lens(["site": site, "css": look.css, "changes": look.changes])?["error"] as? String { return why }
        if let now = await lens(["state": true]).map(Morphed.init) { engine.morphs.trying(now) }
        return nil
    }

    /// Gives the page these changes and no others. Returns why not, if it can't.
    @discardableResult func wear(_ calls: [Any], on site: String) async -> String? { await lens(["site": site, "again": calls])?["error"] as? String }

    /// Holding the Morph button shows the original; letting go brings the morph
    /// back. WebKit runs these in the order they were asked for.
    func peek(_ on: Bool) {
        guard on ? morph.on && !peeking : peeking else { return }
        peeking = on
        showOriginal(on)
    }

    func showOriginal(_ original: Bool) {
        let site = morph.site
        Task { _ = await lens(original ? ["site": site, "remove": true, "shelve": true] : ["site": site, "again": true]) }
    }

    /// Only your own tap calls this. `site` is the one that was on the button.
    func keep(on site: String) async throws {
        guard let now = await lens(["state": true]).map(Morphed.init), now.on, now.site == site else { throw Morphs.Failed(why: "The page changed meanwhile. Nothing was kept.") }
        let old = engine.morphs.kept[site]
        try engine.morphs.keep(site: site, calls: now.calls)
        engine.loadMorphs()
        lookAgain()
        for p in others { p.morphChanged(on: site, from: old?.calls, to: now.calls) }
    }

    func forget(on site: String) async throws {
        let old = engine.morphs.kept[site]
        try engine.morphs.forget(site)
        engine.loadMorphs()
        await lens(["site": site, "remove": true])
        lookAgain()
        for p in others { p.morphChanged(on: site, from: old?.calls, to: []) }
    }

    /// Another tab kept or stopped a morph. Where the old one still is, it goes;
    /// something you're only trying out stays.
    private func morphChanged(on site: String, from old: [Any]?, to new: [Any]) {
        guard let old else { return }
        if let w = worn, w.site == site, w.has(old) { worn = nil }
        if morph.site == site, morph.on || morph.again, morph.has(old) { put(new, on: site, original: morph.again) }
    }
    private var others: [Page] { tabs?.all.filter { $0 !== self } ?? [] }

    private func rememberMorph() {
        // Not on the page again yet since the last time.
        if worn != nil, !morph.on, !morph.again { return }
        if peeking { (morph.on, morph.again) = (true, false) } // a hold ends here
        let kept = engine.morphs.kept[morph.site].map { morph.has($0.calls) } ?? false
        worn = (morph.on || morph.again) && !kept ? morph : nil
    }

    /// Put back what you were trying out, the way you left it.
    private func wearAgain() {
        if let w = worn { put(w.calls, on: w.site, original: w.again) } else {
            Task {
                guard let now = await lens(["state": true]).map(Morphed.init), engine.morphs.isFormer(now) else { return }
                put(engine.morphs.kept[now.site]?.calls ?? [], on: now.site, original: now.again)
            }
        }
    }

    private func put(_ calls: [Any], on site: String, original: Bool) {
        Task {
            guard await wear(calls, on: site) == nil, original else { return }
            await lens(["site": site, "remove": true, "shelve": true])
        }
    }
}

extension Page: WKNavigationDelegate, WKUIDelegate {
    func webView(_: WKWebView, didStartProvisionalNavigation n: WKNavigation!) {
        started = n
        if leaving?.load == nil { leaving?.load = n }
    }

    /// Sent on elsewhere: still the same load.
    func webView(_: WKWebView, didReceiveServerRedirectForProvisionalNavigation n: WKNavigation!) {
        if leaving?.load == nil { leaving?.load = n }
    }

    func webView(_ w: WKWebView, didCommit _: WKNavigation!) {
        arrivals += 1
        // Only a first guess: see `arrived`.
        (shown, leaving, step) = (w.backForwardList.currentItem?.url ?? w.url, nil, nil)
        if waiting == nil { url = shown }
        (counted, waking) = (waking, false)
        (morph, peeking) = (Morphed(), false)
        wearAgain()
        lookAgain()
        (trouble, resend, covered) = (nil, .no, false)
        (questioned, declined, ended, here) = (nil, nil, nil, w.backForwardList.currentItem)
        bar = Shrink()
        tabs?.save()
        // A page that comes back whole doesn't start again, so ask it.
        ask()
    }

    /// An element named "title" takes the place of the page's own.
    private static let `where` = "[location.href, opener !== null, typeof document.title === 'string' ? document.title.slice(0, 300) : '']"

    func ask() {
        // Until a page has arrived, only an empty one could answer.
        guard shown != nil else { return }
        let asked = arrivals
        web?.evaluateJavaScript(Self.where, in: nil, in: .defaultClient) { [weak self] r in
            // A busy page can answer after the next one has taken its place.
            guard let self, arrivals == asked, case .success(let v) = r, let v = v as? [Any], v.count == 3 else { return }
            arrived(at: Address.said(v[0]))
            if let shown, let name = v[2] as? String { engine.library.named(shown, name) }
            if talks, v[1] as? Bool == false { talks = false; tabs?.rest() }
        }
    }

    /// The page on screen says where it is. What WebKit says can be where you
    /// asked to go: a page could wait for that and sit under your bank's name.
    func arrived(at u: URL) {
        if !counted || u != shown {
            counted = true
            engine.library.visited(u)
        }
        guard u != shown else { return }
        // An address you asked for since stays in the bar.
        if waiting == nil, url == shown { url = u }
        shown = u
        tabs?.save()
    }

    func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) {
        if n === asked || !w.isLoading { covered = false }
        // Another load that gives up says nothing about this one.
        if leaving?.load === n || (leaving?.load == nil && started !== n) { leaving = nil }
        // Going back, WebKit may look for a copy first, give up on that, and
        // only then want to send.
        if case .yes = resend, (e as NSError).code == NSURLErrorCancelled {} else { resend = .no }
        guard let t = Trouble(e, asked: url) else {
            // Given up, or the page on screen went somewhere else instead: that
            // page is still here. Unless you've asked for another since.
            if waiting == nil, n === asked || !w.isLoading, let shown, !failed { url = shown }
            return
        }
        // The bar keeps the address that failed, to fix or try again.
        if let u = (e as NSError).userInfo[NSURLErrorFailingURLErrorKey] as? URL { url = u }
        trouble = t
    }

    /// iOS ended the page, usually for memory. Once is normal; twice within a
    /// minute would go on for ever.
    func webViewWebContentProcessDidTerminate(_ w: WKWebView) {
        // One you can't see can wait until you go back to it.
        leaving = nil
        if let tabs, tabs.current !== self { sleep(); if web == nil { return } }
        // Nothing is on screen now, and an empty page's address isn't this one's.
        let now = w.backForwardList.currentItem
        if shown != nil {
            state = saved?.state
            rememberMorph()
            if asking { (ended, questioned) = (now === questioned ? here : now, questioned ?? now) }
        }
        (morph, peeking) = (Morphed(), false)
        // A yes was for the load that ended with it.
        (shown, resend) = (nil, .no)
        arrivals += 1
        // Loading it now would ask about another form under the same words.
        if asking { return }
        let time = ContinuousClock.now
        if let stopped, time - stopped < .seconds(60) {
            trouble = .crashed(Address.shown(url))
        } else {
            w.reload()
        }
        stopped = time
    }

    func webView(_ w: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard ["http", "https", "about", "blob", "data"].contains(a.request.url?.scheme?.lowercased() ?? "") else { return .cancel }
        let u = a.request.url, main = a.targetFrame?.isMainFrame
        let sending = a.request.httpMethod?.uppercased() == "POST"
        // Going back, the list is already at the page it would go to.
        let item = w.backForwardList.currentItem
        if main == true, a.navigationType == .backForward { step = (item, u) }
        // Loading what came from a form could order a second time. When a page
        // is brought back, iOS 26 doesn't say that's what it is. Only then is
        // nothing shown: a window that a form opens starts with an empty page.
        // Just looking for a copy sends nothing.
        let back = shown == nil && sending && a.navigationType != .formSubmitted && a.request.cachePolicy != .returnCacheDataDontLoad
        if back || a.navigationType == .formResubmitted, resend != .sent {
            guard resend == .yes(u), main != true || item === agreed else {
                if main != false {
                    // With nothing shown, it's always the page the list is at. iOS 26
                    // doesn't say when that's going back.
                    (questioned, form) = (shown == nil ? item : step?.to == u ? step?.item : nil, u)
                    (trouble, leaving) = (.sentForm(Address.shown(u)), nil)
                }
                return .cancel
            }
            if main != false { resend = .sent }
        }
        guard main == true else { return .allow }
        // Moving within the page isn't leaving it.
        if sending || u?.fragment() == nil || Self.whole(u) != Self.whole(shown) { leaving = Leaving(sending: sending) }
        return .allow
    }
    private static func whole(_ u: URL?) -> Substring? { u?.absoluteString.prefix { $0 != "#" } }

    /// A window becomes a tab of its own.
    func webView(_: WKWebView, createWebViewWith c: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures _: WKWindowFeatures) -> WKWebView? {
        guard ["", "http", "https", "about", "blob"].contains(a.request.url?.scheme?.lowercased() ?? "") else { return nil }
        return tabs?.window(from: self, c)
    }

    /// Only a window may close itself.
    func webViewDidClose(_: WKWebView) { if isWindow { tabs?.close(self) } }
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
