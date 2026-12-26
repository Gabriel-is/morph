// The iPhone app's first bite: tracker blocking, addresses, and pages that
// don't open. Pages come from the Mac tests' fixtures (server.mjs).
import Network
import WebKit
import XCTest
@testable import Morph

private let port = UInt16(ProcessInfo.processInfo.environment["MORPH_PORT"] ?? "") ?? 0
private let site = "news.morph.test"

@MainActor final class BrowserTests: XCTestCase {
    override func setUp() async throws { try await tell("__clear") }

    // ---- Helpers ----

    struct Request: Decodable { let host, path, query: String; let ws: Bool }

    @discardableResult func tell(_ path: String) async throws -> Data { try await URLSession.shared.data(from: URL(string: "http://127.0.0.1:\(port)/\(path)")!).0 }
    func arrived() async throws -> [Request] { try JSONDecoder().decode([Request].self, from: await tell("__log")) }

    /// Every request goes to the fixture server.
    func engine(rules: URL? = Bundle.main.url(forResource: "Rules", withExtension: nil)) -> Engine {
        let store = WKWebsiteDataStore.nonPersistent()
        store.proxyConfigurations = [ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: .init(rawValue: port)!))]
        return Engine(rules: rules, store: store)
    }

    /// In a window, so it's drawn as it would be.
    func page(_ e: Engine) -> TestPage {
        let p = TestPage(e)
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        scene.windows.first!.rootViewController!.view.addSubview(p.web)
        addTeardownBlock { @MainActor in p.web.removeFromSuperview() }
        return p
    }

    func until(_ what: String, _ seconds: Double = 20, _ ok: () async throws -> Bool) async throws {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end { if try await ok() { return }; try await Task.sleep(for: .milliseconds(10)) }
        XCTFail("waited \(seconds) s for \(what)")
        throw CancellationError()
    }

    func js(_ p: Page, _ s: String) async throws { _ = try await p.web.callAsyncJavaScript(s, arguments: [:], in: nil, contentWorld: .page) }

    // ---- Tracker blocking ----

    /// Load the "Reject all" site and press the button; returns what arrived.
    func rejectAll(_ p: Page) async throws -> [Request] {
        p.go("https://\(site)/tracking/reject-all.html")
        try await until("the page") { p.title == "Tracking: Reject all" && !p.loading }
        try await js(p, "document.getElementById('reject').click()")
        try await until("the site's own script, after") { try await arrived().contains { $0.host == site && $0.path == "/content/main.js" && $0.query.contains("phase=after") } }
        try await Task.sleep(for: .seconds(2)) // time for a leak to show up
        return try await arrived()
    }
    func trackers(_ all: [Request]) -> [Request] { all.filter { $0.host != site && $0.path != "/en_US/sdk.js" } }

    func testTrackersNeverArrive() async throws {
        let e = engine()
        let all = try await rejectAll(page(e))
        for t in e.timings { print("measured: \(t.list) \(t.compiled ? "compiled" : "loaded") in \(t.ms) ms") }
        XCTAssertEqual(e.missing, [])
        XCTAssertEqual(trackers(all).map { "\($0.ws ? "ws " : "")\($0.host)\($0.path)\($0.query)" }, [])
        for phase in ["before", "after"] { XCTAssertTrue(all.contains { $0.path == "/en_US/sdk.js" && $0.query.contains(phase) }, "Facebook login loads (\(phase))") }
        XCTAssertTrue(all.contains { $0.ws && $0.host == site }, "the site's own live connection works")
    }

    func testPositiveControlTrackersArriveWithoutTheRules() async throws {
        let e = engine()
        let p = page(e)
        _ = await e.ready()
        e.content.removeAllContentRuleLists()
        let all = trackers(try await rejectAll(p))
        print("measured: control: \(all.count) tracker requests from \(Set(all.map(\.host)).count) hosts, \(all.filter(\.ws).count) live connections")
        XCTAssertGreaterThan(Set(all.map(\.host)).count, 20)
        XCTAssertTrue(all.contains { $0.ws })
    }

    func testAnotherListCannotSwitchTheBuiltInOneOff() async throws {
        let e = engine()
        let p = page(e)
        _ = await e.ready()
        let allow = try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "test-allow-all", encodedContentRuleList: #"[{"trigger":{"url-filter":".*"},"action":{"type":"ignore-previous-rules"}}]"#)
        e.content.add(allow!)
        let left = trackers(try await rejectAll(p)).map(\.host)
        XCTAssertEqual(left, [])
    }

    func testSecondStartUsesTheCompiledRules() async throws {
        _ = await engine().ready()
        let again = engine()
        _ = await again.ready()
        XCTAssertEqual(again.timings.count, Engine.lists.count)
        XCTAssertFalse(again.timings.contains { $0.compiled })
    }

    func testWithoutTheBuiltInListNoPageOpens() async throws {
        let rules = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: rules) }
        let p = page(engine(rules: rules))
        p.go("https://\(site)/page?t=A")
        try await until("the reason") { p.trouble == .noBlocking }
        try await Task.sleep(for: .milliseconds(500))
        let all = try await arrived()
        XCTAssertEqual(all.count, 0)
        // "Try again" really does.
        try FileManager.default.copyItem(at: Bundle.main.url(forResource: "Rules", withExtension: nil)!, to: rules)
        p.reload()
        try await until("A") { p.title == "A" }
        XCTAssertNil(p.trouble)
    }

    /// Names that only start like a tracker's aren't trackers.
    func testOnlyTheNamedSitesAreBlocked() async throws {
        let p = page(engine())
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        try await js(p, """
            for (const u of ['google-analytics.com/x', 'google-analytics.community/x', 'www.facebook.com/tr?id=1', 'www.facebook.com/tr', 'www.facebook.com/translations'])
              await fetch('https://' + u, { mode: 'no-cors' }).catch(() => {});
            """)
        let got = try await arrived().filter { $0.host != site }.map { $0.host + $0.path }
        XCTAssertEqual(got, ["google-analytics.community/x", "www.facebook.com/translations"])
    }

    /// hiding.json is what the bundler makes of a small list with every kind of
    /// exception (crates/bundle/src/ios.rs).
    func testHidingFollowsTheListsExceptions() async throws {
        let e = engine()
        let p = page(e)
        _ = await e.ready()
        e.content.removeAllContentRuleLists()
        let rules = try String(contentsOf: Bundle(for: Self.self).url(forResource: "hiding", withExtension: "json")!, encoding: .utf8)
        e.content.add(try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "test-hiding", encodedContentRuleList: rules)!)
        for (host, hidden) in [
            "www.other.test": "plain ad sponsor",
            "news.test": "plain sponsor", "www.news.test": "plain sponsor",
            "shop.test": "plain ad promo", "www.shop.test": "plain ad promo",
            "www.quiet.test": "own",
        ] {
            p.go("https://\(host)/page?t=\(host)")
            try await until(host) { p.title == host && !p.loading }
            // The image comes from elsewhere, where other rules apply.
            let got = try await p.web.callAsyncJavaScript("""
                const all = ['plain', 'ad', 'sponsor', 'promo', 'own'];
                document.body.insertAdjacentHTML('beforeend', all.map((c) => `<div class="${c}">x</div>`).join(''));
                await new Promise((r) => { const i = new Image(); i.onload = i.onerror = r; i.src = 'https://img.test/x.png'; });
                await new Promise((r) => setTimeout(r, 100));
                return all.filter((c) => getComputedStyle(document.querySelector('.' + c)).display === 'none').join(' ');
                """, arguments: [:], in: nil, contentWorld: .page) as? String
            XCTAssertEqual(got, hidden, host)
        }
    }

    func testAdsLeaveNoHole() async throws {
        let e = engine()
        let p = page(e)
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        let seen = try await p.web.callAsyncJavaScript("""
            document.body.insertAdjacentHTML('beforeend', '<div id="ad_banner">ad</div><div id="story">story</div>');
            return ['ad_banner', 'story'].map((id) => getComputedStyle(document.getElementById(id)).display).join();
            """, arguments: [:], in: nil, contentWorld: .page) as? String
        XCTAssertEqual(seen, "none,block")
        // What a page load costs with and without the lists.
        for lists in [true, false] {
            if !lists { e.content.removeAllContentRuleLists() }
            var ms: [Double] = []
            for n in 0..<11 {
                let began = Date()
                p.go("https://\(site)/page?t=\(lists)\(n)")
                try await until("page \(n)") { p.title == "\(lists)\(n)" && !p.loading }
                ms.append(Date().timeIntervalSince(began) * 1000)
            }
            print("measured: a small page opens in \(Int(ms.sorted()[5])) ms \(lists ? "with" : "without") the lists")
        }
    }

    func testATrackersOwnSiteStillOpensWhenYouGoThere() async throws {
        let p = page(engine())
        p.go("https://www.google-analytics.com/page?t=Itself")
        try await until("the page") { p.title == "Itself" }
        XCTAssertNil(p.trouble)
    }

    // ---- Pages that don't open ----

    func testASiteThatIsDownSaysSoAndCanBeTriedAgain() async throws {
        let p = page(engine())
        p.go("\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        try await tell("__down")
        p.go("down.test/page?t=B")
        try await until("the reason") { p.trouble != nil }
        print("measured: a dead connection reads as \(p.trouble!)")
        XCTAssertEqual(p.url?.absoluteString, "https://down.test/page?t=B", "the address stays")
        XCTAssertTrue(p.hasBack)
        p.back()
        XCTAssertNil(p.trouble)
        XCTAssertEqual(p.url?.query(), "t=A", "back is the page that was there")
        p.go("down.test/page?t=B")
        try await until("the reason again") { p.trouble != nil }
        try await tell("__clear")
        p.reload()
        try await until("B") { p.title == "B" }
        XCTAssertNil(p.trouble)
    }

    func testAnUntrustedCertificateStopsThePage() async throws {
        let p = page(engine())
        p.trusting = false
        p.go("https://\(site)/page?t=A")
        try await until("the reason") { p.trouble != nil }
        XCTAssertEqual(p.trouble, .notSafe(site))
        XCTAssertFalse(p.trouble!.canRetry)
        let all = try await arrived()
        XCTAssertEqual(all.count, 0)
    }

    func testAPageThatKeepsStoppingIsNotReloadedForEver() async throws {
        let p = page(engine())
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        p.webViewWebContentProcessDidTerminate(p.web)
        XCTAssertNil(p.trouble, "once is normal")
        try await until("it to come back") { try await arrived().filter { $0.path == "/page" }.count == 2 }
        p.webViewWebContentProcessDidTerminate(p.web)
        XCTAssertEqual(p.trouble, .crashed(site))
        p.reload()
        try await until("a third, asked for") { try await arrived().filter { $0.path == "/page" }.count == 3 }
        XCTAssertNil(p.trouble)
    }

    /// Each way a page can send you to a site that never answers, while staying
    /// on screen itself.
    func testTheBarNamesThePageOnScreenWhileAnotherIsOnItsWay() async throws {
        let p = page(engine())
        for (n, way) in [
            "document.getElementById('new').click()",
            "location.href = 'https://slow.test/never'",
            "const a = document.createElement('a'); a.href = 'https://slow.test/never'; document.body.append(a); a.click()",
            "window.open('https://slow.test/never')",
            "const f = document.createElement('form'); f.method = 'post'; f.action = 'https://slow.test/never'; document.body.append(f); f.submit()",
        ].enumerated() {
            try await tell("__clear")
            p.go("https://\(site)/page?t=\(n)")
            try await until("page \(n)") { p.title == "\(n)" && !p.loading }
            try await js(p, way)
            if way.hasPrefix("window.open") { try await Task.sleep(for: .milliseconds(300)) } else { // WebKit may refuse a window nobody tapped for
                try await until("the request, \(way)") { try await arrived().contains { $0.host == "slow.test" } }
            }
            try await Task.sleep(for: .milliseconds(200))
            XCTAssertEqual(p.url?.host(), site, way)
            p.stop()
        }
    }

    /// You type an address, and the page still on screen goes somewhere that
    /// never answers. It can't stay there under the name you typed.
    func testAPageCannotTakeTheNameYouTyped() async throws {
        let p = page(engine())
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        p.go("https://bank.test/never")
        try await until("the bank's request") { try await arrived().contains { $0.host == "bank.test" } }
        try await js(p, "location.href = 'https://slow.test/never'")
        try await until("the page's own request") { try await arrived().contains { $0.host == "slow.test" } }
        try await until("the page's own name") { p.url?.host() == site }
        // Asking again, in the middle of that, does what you ask.
        p.go("https://bank.test/page?t=Bank")
        try await until("the bank") { p.title == "Bank" }
        XCTAssertEqual(p.url?.host(), "bank.test")
    }

    func testTheBarFollowsAPageThatChangesItsOwnAddress() async throws {
        let p = page(engine())
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        try await js(p, "history.pushState(null, '', '/other')")
        try await until("the new address") { p.url?.path() == "/other" }
    }

    func testStoppingGoesBackToTheNameOfThePageOnScreen() async throws {
        let p = page(engine())
        p.go("https://\(site)/page?t=A")
        try await until("A") { p.title == "A" && !p.loading }
        p.go("https://slow.test/never")
        XCTAssertEqual(p.url?.host(), "slow.test", "what you typed shows at once")
        try await until("the request") { try await arrived().contains { $0.host == "slow.test" } }
        p.stop()
        XCTAssertEqual(p.url?.host(), site)
    }

    func testReasonsInPlainWords() {
        func why(_ code: Int) -> Trouble? { Trouble(NSError(domain: NSURLErrorDomain, code: code), asked: URL(string: "https://www.a.test/x")) }
        XCTAssertEqual(why(NSURLErrorNotConnectedToInternet), .offline)
        XCTAssertEqual(why(NSURLErrorCannotFindHost), .notFound("a.test"))
        XCTAssertEqual(why(NSURLErrorTimedOut), .noAnswer("a.test"))
        XCTAssertEqual(why(NSURLErrorServerCertificateHasBadDate), .notSafe("a.test"))
        XCTAssertNil(why(NSURLErrorCancelled))
        XCTAssertNil(Trouble(NSError(domain: "WebKitErrorDomain", code: 102), asked: nil))
    }

    // ---- The bar ----

    func testWhatIsTyped() {
        for (typed, opens) in [
            "example.com": "https://example.com", " example.com/a?b=c ": "https://example.com/a?b=c", "http://example.com": "http://example.com",
            "HTTPS://Example.com/A": "HTTPS://Example.com/A", "localhost:3000/x": "https://localhost:3000/x", "192.168.1.1": "https://192.168.1.1", "bücher.de": "https://xn--bcher-kva.de",
        ] { XCTAssertEqual(Address.url(for: typed)?.absoluteString, opens, typed) }
        for (typed, asks) in [
            "cats": "cats", "what is example.com": "what%20is%20example.com", "3.14": "3.14", "me@example.com": "me@example.com", "c++ & rust": "c%2B%2B%20%26%20rust",
            "site:a.test cats": "site:a.test%20cats", "note: buy milk": "note:%20buy%20milk", "hello.": "hello.",
        ] { XCTAssertEqual(Address.url(for: typed)?.absoluteString, "https://duckduckgo.com/?q=\(asks)", typed) }
        for typed in ["", "  ", "javascript:alert(1)", "JavaScript:alert(1)", "file:///etc/passwd", "data:text/html,x", "ftp://a.test", "https://"] { XCTAssertNil(Address.url(for: typed), typed) }
    }

    func testWhatTheBarShows() {
        for (url, shown) in ["https://www.example.com/a": "example.com", "http://example.com": "Not secure · example.com", "https://a.test:8443/": "a.test:8443", "about:blank": ""] {
            XCTAssertEqual(Address.shown(URL(string: url)), shown)
        }
    }

    func testTheBarShrinksGoingDownAndComesBackGoingUp() {
        var b = Shrink()
        func scroll(_ ys: [Double]) { for y in ys { b.scrolled(to: y, most: 1000) } }
        scroll([10, 30]); XCTAssertFalse(b.small, "a small move changes nothing")
        scroll([60, 90]); XCTAssertTrue(b.small)
        scroll([80, 70, 500]); XCTAssertTrue(b.small)
        scroll([480, 455]); XCTAssertFalse(b.small)
        scroll([1000, 1060]); XCTAssertTrue(b.small)
        scroll([1030, 1000]); XCTAssertTrue(b.small, "bouncing back at the end isn't scrolling up")
        scroll([5, -40]); XCTAssertFalse(b.small)
        b = Shrink()
        for y in [0, 50, 0.0] { b.scrolled(to: y, most: 0) }
        XCTAssertFalse(b.small, "a page that fits has nothing to scroll")
    }
}

/// A page that trusts the fixture server's own certificate.
@MainActor final class TestPage: Page {
    var trusting = true
    @objc(webView:didReceiveAuthenticationChallenge:completionHandler:)
    func webView(_: WKWebView, didReceive c: URLAuthenticationChallenge, completionHandler done: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        if trusting, let t = c.protectionSpace.serverTrust { done(.useCredential, URLCredential(trust: t)) } else { done(.performDefaultHandling, nil) }
    }
}
