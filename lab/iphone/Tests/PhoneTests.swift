// Does Morph's page morphing, tracker blocking, tabs and imported data work on
// Apple's engine? Pages come from the Mac tests' fixtures (server.mjs).
import Network
import WebKit
import XCTest
@testable import MorphPhone

private let port = UInt16(47391)
private let site = "news.morph.test"

@MainActor final class PhoneTests: XCTestCase, WKNavigationDelegate {
    var profile: URL!

    override func setUp() async throws {
        profile = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: profile, withIntermediateDirectories: true)
        _ = try await get("__clear")
    }
    override func tearDown() async throws { try? FileManager.default.removeItem(at: profile) }

    // ---- Helpers ----

    struct Request: Decodable { let host, path, query: String; let ws: Bool; let gpc: String? }

    func get(_ path: String) async throws -> Data { try await URLSession.shared.data(from: URL(string: "http://127.0.0.1:\(port)/\(path)")!).0 }
    func arrived() async throws -> [Request] { try JSONDecoder().decode([Request].self, from: await get("__log")) }

    /// Every request goes to the fixture server.
    func engine(blocking: Bool = false) async -> Engine {
        let e = Engine(profile: profile)
        let store = WKWebsiteDataStore.nonPersistent()
        store.proxyConfigurations = [ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: .init(rawValue: port)!))]
        e.store = store
        await e.start(blocking: blocking)
        return e
    }

    /// Open windows, so pages are drawn as they would be.
    func show(_ w: WKWebView) {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        scene.windows.first!.rootViewController!.view.addSubview(w)
        addTeardownBlock { @MainActor in w.removeFromSuperview() }
    }

    func open(_ e: Engine, _ path: String) async throws -> WKWebView {
        let w = e.webView()
        w.navigationDelegate = self
        show(w)
        w.load(URLRequest(url: URL(string: "https://\(site)/\(path)")!))
        try await until("\(path) to load") { !w.isLoading && w.url != nil }
        return w
    }

    func until(_ what: String, _ seconds: Double = 15, _ ok: () async throws -> Bool) async throws {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end { if try await ok() { return }; try await Task.sleep(for: .milliseconds(50)) }
        XCTFail("waited \(seconds) s for \(what)")
        throw CancellationError()
    }

    nonisolated func webView(_: WKWebView, respondTo c: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        guard let t = c.protectionSpace.serverTrust else { return (.performDefaultHandling, nil) }
        return (.useCredential, URLCredential(trust: t)) // the fixture server's own certificate
    }

    func js(_ w: WKWebView, _ s: String) async throws -> String { "\(try await w.callAsyncJavaScript("return \(s)", arguments: [:], in: nil, contentWorld: .page) ?? "nil")" }
    let background = "getComputedStyle(document.body).backgroundColor"
    let red = "body { background: rgb(9, 0, 0) !important }"

    // ---- Morphs ----

    func testMorphAppliesAndUndoesExactlyUnderAStrictCSP() async throws {
        let w = try await open(await engine(), "lens.html")
        let before = try await js(w, "document.body.innerHTML")
        let r = try await w.lens(["css": red, "changes": [
            ["do": "hide", "selector": "#promo"], ["do": "text", "selector": "h1", "text": "My paper"],
            ["do": "move", "selector": "#stories li", "contains": "ai", "to": "end", "target": "#stories"],
        ]])
        XCTAssertNil(r["error"])
        XCTAssertEqual(r["changed"] as? Int, 3)
        let during = try await js(w, "[\(background), document.querySelector('h1').textContent, document.querySelector('#promo').checkVisibility(), document.querySelector('#stories').lastChild.textContent].join('|')")
        XCTAssertEqual(during, "rgb(9, 0, 0)|My paper|false|Second story about AI")
        try await w.lens(["remove": true])
        let after = try await js(w, "document.body.innerHTML")
        XCTAssertEqual(after, before)
        let color = try await js(w, background)
        XCTAssertEqual(color, "rgb(255, 255, 255)")
    }

    func testMorphCannotLoadWriteOnControlsOrReadFields() async throws {
        let w = try await open(await engine(), "lens.html")
        for bad: [String: Any] in [
            ["css": "input { background: url(https://evil.test/a) }", "changes": []],
            ["css": "input[value^=h] { color: red }", "changes": []],
            ["css": "#del::before { content: 'Cancel' }", "changes": []],
            ["changes": [["do": "text", "selector": "#del b", "text": "Cancel"]]],
            ["changes": [["do": "hide", "selector": "#del b"]]],
        ] {
            let r = try await w.lens(bad)
            XCTAssertNotNil(r["error"], "\(bad)")
        }
        let evil = try await arrived().filter { $0.host == "evil.test" }
        XCTAssertEqual(evil.count, 0)
    }

    func testPageCannotSeeMorphsWorld() async throws {
        let w = try await open(await engine(), "lens.html")
        try await w.lens(["css": red, "changes": []])
        let seen = try await js(w, "[typeof __morphLens, typeof __morphSays].join()")
        XCTAssertEqual(seen, "undefined,undefined")
    }

    func testMacFileAppliesBeforeThePageFirstDraws() async throws {
        // Byte for byte what the Mac writes.
        let dir = profile.appending(path: "lenses")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(#"{"version":1,"site":"news.morph.test","calls":[{"css":"body { background: rgb(9, 0, 0) !important }","changes":[]},{"css":null,"changes":[{"do":"hide","selector":"aside"},{"do":"text","selector":"h1","text":"Mine"}]}]}"#.utf8).write(to: dir.appending(path: "news.morph.test.json"))
        let w = try await open(await engine(), "flash")
        try await until("frames") { try await js(w, "seen.length > 9") == "1" }
        // First what its script saw while the page was still being read, then each frame.
        let seen = try await js(w, "seen.join('|')").components(separatedBy: "|")
        print("measured: while reading: \(seen[0]); frames: \(seen.dropFirst())")
        XCTAssertFalse(seen.contains { $0.contains("255") }, "the original colour was never there")
        XCTAssertEqual(Set(seen.dropFirst()), ["rgb(9, 0, 0),false"], "no frame had the sidebar")
        let h1 = try await js(w, "document.querySelector('h1').textContent")
        XCTAssertEqual(h1, "Mine")
        // Another site isn't touched.
        w.load(URLRequest(url: URL(string: "https://other.test/flash")!))
        try await until("the other site") { !w.isLoading && w.url?.host() == "other.test" }
        let other = try await js(w, background)
        XCTAssertEqual(other, "rgb(255, 255, 255)")
    }

    func testKeepAndForgetFromATab() async throws {
        let e = await engine()
        let tabs = Tabs(e)
        let tab = tabs.open()
        let w = tab.wake()
        let trust = Trust(tab)
        w.navigationDelegate = trust
        show(w)
        tab.go("https://\(site)/lens.html")
        try await until("the page") { !w.isLoading && w.url?.path() == "/lens.html" }
        await tab.morph(Look(id: "x", css: red))
        try await until("the mark") { tab.remixed }
        await tab.showOriginal()
        try await until("the original") { !tab.remixed }
        await tab.showMorph()
        try await until("the morph again") { tab.remixed }
        await tab.keep()
        XCTAssertEqual(Lens.all(in: profile).map(\.site), [site])
        w.reload()
        try await until("the kept morph") { let c = try await js(w, background); return !w.isLoading && c == "rgb(9, 0, 0)" }
        await tab.forget()
        w.reload()
        try await Task.sleep(for: .milliseconds(300))
        try await until("the original for good") { let c = try await js(w, background); return !w.isLoading && c == "rgb(255, 255, 255)" }
    }

    // ---- Tracker blocking ----

    /// Load the "Reject all" site and press the button; returns what arrived.
    func rejectAll(_ e: Engine) async throws -> [Request] {
        let w = try await open(e, "tracking/reject-all.html")
        _ = try await js(w, "document.getElementById('reject').click()")
        try await until("the site's own script, after") { try await arrived().contains { $0.host == site && $0.path == "/content/main.js" && $0.query.contains("phase=after") } }
        try await Task.sleep(for: .seconds(2)) // time for a leak to show up
        let sw = try await js(w, "['serviceWorker' in navigator, typeof SharedWorker, navigator.globalPrivacyControl].join()")
        print("measured: service worker, shared worker, GPC: \(sw)")
        let all = try await arrived()
        print("measured: workers that ran: \(Set(all.filter { $0.host == site && $0.query.contains("phase=worker") }.map(\.query)).sorted())")
        return all
    }
    func trackers(_ all: [Request]) -> [Request] { all.filter { $0.host != site && $0.path != "/en_US/sdk.js" } }

    func testTrackersNeverArrive() async throws {
        let e = await engine(blocking: true)
        XCTAssertNil(e.problem)
        for t in e.timings { print("measured: \(t.list) \(t.compiled ? "compiled" : "loaded") in \(t.ms) ms") }
        XCTAssertEqual(e.timings.count, 5)
        let all = try await rejectAll(e)
        XCTAssertEqual(trackers(all).map { "\($0.ws ? "ws " : "")\($0.host)\($0.path)\($0.query)" }, [])
        for phase in ["before", "after"] { XCTAssertTrue(all.contains { $0.path == "/en_US/sdk.js" && $0.query.contains(phase) }, "Facebook login loads (\(phase))") }
        XCTAssertTrue(all.contains { $0.ws && $0.host == site }, "the site's own live connection works")
    }

    func testPositiveControlTrackersArriveWithBlockingOff() async throws {
        let all = trackers(try await rejectAll(await engine()))
        print("measured: control: \(all.count) tracker requests from \(Set(all.map(\.host)).count) hosts, \(all.filter(\.ws).count) live connections")
        XCTAssertGreaterThan(Set(all.map(\.host)).count, 20)
        XCTAssertTrue(all.contains { $0.ws })
    }

    func testAnotherListCannotSwitchTheBuiltInOneOff() async throws {
        let e = await engine(blocking: true)
        let allow = try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "allow-all", encodedContentRuleList: #"[{"trigger":{"url-filter":".*"},"action":{"type":"ignore-previous-rules"}}]"#)
        e.content.add(allow!)
        let left = trackers(try await rejectAll(e)).map(\.host)
        XCTAssertEqual(left, [])
    }

    func testSecondStartUsesTheCompiledRules() async throws {
        _ = await engine(blocking: true)
        let again = await engine(blocking: true)
        for t in again.timings { print("measured: second start: \(t.list) \(t.compiled ? "compiled" : "loaded") in \(t.ms) ms") }
        XCTAssertFalse(again.timings.contains { $0.compiled })
    }

    func testWhatThisWebViewCanDo() async throws {
        let w = try await open(await engine(), "lens.html")
        for (what, ask) in [
            ("service workers", "'serviceWorker' in navigator"), ("passkeys", "typeof PublicKeyCredential"), ("moveBefore", "typeof Element.prototype.moveBefore"),
            ("WebRTC", "typeof RTCPeerConnection"), ("H.264", "document.createElement('video').canPlayType('video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"')"),
            ("HEVC", "document.createElement('video').canPlayType('video/mp4; codecs=\"hvc1.1.6.L93.B0\"')"), ("push", "typeof PushManager"), ("user agent", "navigator.userAgent"),
        ] { print("measured: \(what): \(try await js(w, ask))") }
        let faint = try await w.lens(["css": "body { background: #fff !important } p { color: #eee !important }", "changes": []])
        print("measured: hard to read after a bad morph: \(faint["faint"] ?? "?")")
        XCTAssertGreaterThan(faint["faint"] as? Int ?? 0, 0)
    }

    // ---- Tabs ----

    func testTabsUnloadAndComeBackWithHistoryAndScroll() async throws {
        let e = await engine()
        let tabs = Tabs(e)
        tabs.awake = 1
        let one = tabs.open()
        var trust = Trust(one)
        one.wake().navigationDelegate = trust
        show(one.web!)
        for t in ["A", "B"] {
            one.go("https://\(site)/page?t=\(t)")
            try await until(t) { one.web?.isLoading == false && one.title == t }
        }
        _ = try await js(one.web!, "scrollTo(0, 2000)")
        try await Task.sleep(for: .milliseconds(500))
        let two = tabs.open(URL(string: "https://\(site)/page?t=C"))
        XCTAssertNil(one.web, "a tab that isn't seen leaves memory")
        XCTAssertNotNil(two.web)
        tabs.saveNow()

        // As after a restart.
        let later = Tabs(e)
        later.restore()
        XCTAssertEqual(later.all.map(\.title).first, "B")
        XCTAssertEqual(later.all.count, 2)
        XCTAssertEqual(later.current, two.id)
        let back = later.all[0]
        XCTAssertNil(back.web, "only the tab on screen loads")
        trust = Trust(back)
        // The delegate has to be there before the page loads, for the test's certificate.
        later.show(back)
        back.web!.navigationDelegate = trust
        show(back.web!)
        try await until("B again") { back.web?.isLoading == false && back.web?.title == "B" }
        try await until("its scroll position") { try await Double(js(back.web!, "scrollY")) ?? 0 > 1900 }
        XCTAssertEqual(back.web!.backForwardList.backList.last?.url.query(), "t=A", "Back still works")
    }

    // ---- What came from Chrome ----

    func testReadsTheMacsBookmarksAndHistory() throws {
        let marks = profile.appending(path: "Bookmarks"), history = profile.appending(path: "History")
        try Data(#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bookmarks Bar","children":[{"type":"url","name":"Ünï","url":"https://a.test/"},{"type":"folder","name":"Deep","children":[{"type":"url","name":"bad","url":"javascript:alert(1)"},{"type":"url","name":"B","url":"https://b.test/"}]}]},"other":{"type":"folder","name":"Other","children":[]}},"version":1}"#.utf8).write(to: marks)
        let b = try Library.bookmarks(marks)
        XCTAssertEqual(b.map(\.name), ["Bookmarks Bar"])
        XCTAssertEqual(b[0].children?.map(\.name), ["Ünï", "Deep"])
        XCTAssertEqual(b[0].children?[1].children?.map(\.name), ["B"], "no javascript: entries")
        // The schema Morph's own import uses.
        let sql = try String(contentsOf: Bundle(for: PhoneTests.self).url(forResource: "history", withExtension: "sql")!, encoding: .utf8)
        try sqlite(history, sql + "; INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time, hidden) VALUES ('https://old.test/', 'Old', 1, 0, 13000000000000000, 0), ('https://new.test/', 'New', 1, 0, 13400000000000000, 0), ('file:///etc/passwd', 'x', 1, 0, 13400000000000001, 0)")
        let h = try Library.history(history)
        XCTAssertEqual(h.map(\.title), ["New", "Old"])
        XCTAssertEqual(h[0].last.timeIntervalSince1970, 1_755_526_400, accuracy: 1)
    }
}

/// A tab's own delegate, plus trust in the fixture server's certificate.
@MainActor private final class Trust: NSObject, WKNavigationDelegate {
    let tab: Tab
    init(_ t: Tab) { tab = t }
    func webView(_ w: WKWebView, didCommit n: WKNavigation!) { tab.webView(w, didCommit: n) }
    nonisolated func webView(_: WKWebView, respondTo c: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        guard let t = c.protectionSpace.serverTrust else { return (.performDefaultHandling, nil) }
        return (.useCredential, URLCredential(trust: t))
    }
}

import SQLite3
private func sqlite(_ file: URL, _ sql: String) throws {
    var db: OpaquePointer?
    defer { sqlite3_close(db) }
    guard sqlite3_open(file.path, &db) == SQLITE_OK, sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK else { throw NSError(domain: String(cString: sqlite3_errmsg(db)), code: 1) }
}
