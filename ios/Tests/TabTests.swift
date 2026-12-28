// Tabs: sleeping, waking, coming back after a restart, and windows that pages open.
import SwiftUI
import WebKit
import XCTest
@testable import Morph

@MainActor final class TabTests: PhoneTests {
    func tabs(_ e: Engine, file: URL? = nil) -> Tabs {
        let t = Tabs(file: file) { TestPage(e) }
        addTeardownBlock { @MainActor in for p in t.all { p.end() } }
        return t
    }

    func file() -> URL { folder().appending(path: "tabs") }

    func opened(_ p: Page, _ path: String, host: String = site) async throws {
        p.go("https://\(host)\(path)")
        try await until(path) { p.web?.url?.host() == host && p.web?.url?.absoluteString.hasSuffix(path) == true && !p.loading && !p.title.isEmpty }
    }

    // ---- Sleeping ----

    func testATabSleepsAndComesBackWithItsHistoryAndPlace() async throws {
        let e = engine(), f = file()
        let t = tabs(e, file: f)
        t.restore()
        t.awake = 1
        let one = t.current
        try await opened(one, "/page?t=A")
        try await opened(one, "/tall?t=B")
        try await js(one, "scrollTo(0, 2000)")
        try await until("the scroll") { one.web!.scrollView.contentOffset.y > 100 }
        try await Task.sleep(for: .seconds(1)) // WebKit notes the place within about half of one
        let two = t.open(URL(string: "https://\(site)/page?t=C"))
        XCTAssertNil(one.web, "a tab that isn't seen leaves memory")
        XCTAssertEqual(one.title, "B")
        try await until("C") { two.title == "C" && !two.loading }

        // The app starts again.
        t.saveNow()
        try await tell("__clear")
        let later = tabs(engine(), file: f)
        later.awake = 1
        later.restore()
        XCTAssertEqual(later.all.map(\.title), ["B", "C"])
        XCTAssertEqual(later.current.id, two.id)
        try await until("C again") { later.current.web != nil && !later.current.loading && later.current.title == "C" }
        let back = later.all[0]
        XCTAssertNil(back.web, "only the tab on screen loads")
        let loaded = try await arrived()
        XCTAssertFalse(loaded.contains { $0.query.contains("t=B") })
        later.show(back)
        try await until("its place") {
            guard back.web != nil, let y = try await value(back, "scrollY") as? Double else { return false }
            return y > 1900
        }
        XCTAssertTrue(back.hasBack)
        back.back()
        try await until("A") { back.title == "A" }
    }

    func testTheOnesSeenLongestAgoSleepFirst() async throws {
        let t = tabs(engine())
        t.awake = 2
        var all: [Page] = []
        for n in ["A", "B", "C"] {
            let p = t.open(URL(string: "https://\(site)/page?t=\(n)"))
            try await until(n) { p.title == n && !p.loading }
            all.append(p)
        }
        XCTAssertEqual(all.map { $0.web != nil }, [false, true, true])
        t.show(all[0])
        try await until("A") { all[0].web != nil && !all[0].loading }
        XCTAssertEqual(all.map { $0.web != nil }, [true, false, true])
        t.rest(keeping: 1)
        XCTAssertEqual(all.map { $0.web != nil }, [true, false, false], "memory is short")
    }

    /// What WebKit saved may be of no use to a later version of it.
    func testATabWakesWithoutUsefulState() async throws {
        let t = tabs(engine())
        let p = t.current
        p.restore(.init(id: UUID(), url: URL(string: "https://\(site)/page?t=A")!, title: "Old", state: Data("rubbish".utf8)))
        t.show(p)
        XCTAssertEqual(p.title, "Old")
        try await until("A") { p.title == "A" }
    }

    /// The address that didn't open is what comes back, not the page before it.
    func testATabThatFailedTriesAgainWhenItWakes() async throws {
        let t = tabs(engine())
        t.awake = 1
        let p = t.current
        try await opened(p, "/page?t=A")
        try await tell("__down")
        p.go("down.test/page?t=B")
        try await until("the reason") { p.trouble != nil }
        try await tell("__clear")
        t.open()
        XCTAssertNil(p.web)
        t.show(p)
        try await until("B") { p.title == "B" && !p.loading }
        XCTAssertTrue(p.canGoBack)
    }

    /// Waking an "Order placed" page must not order again.
    func testAFormIsNotSentTwice() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        func orders() async throws -> Int { try await arrived().filter { $0.method == "POST" }.count }
        try await opened(p, "/form")
        try await js(p, "document.forms[0].submit()")
        try await until("the order") { p.title == "/order" && !p.loading }
        t.open()
        XCTAssertNil(p.web)
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        t.show(p)
        try await until("the question") { p.trouble == .sentForm(site) }
        var n = try await orders()
        XCTAssertEqual(n, 1)
        try await Task.sleep(for: .milliseconds(600)) // whatever still asks the empty page
        XCTAssertEqual(p.url?.path(), "/order")
        p.reload() // "Send again"
        try await until("the page") { p.trouble == nil && p.title == "/order" && !p.loading && p.web?.url != nil }
        n = try await orders()
        XCTAssertEqual(n, 2)
        // The page is there now, and Reload would send too.
        p.reload()
        try await until("the question again") { p.trouble == .sentForm(site) }
        n = try await orders()
        XCTAssertEqual(n, 2)
    }

    /// Two forms, then Back: what's sent again is the one you're asked about.
    func testBackToAFormAsksAboutThatForm() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        func posts() async throws -> [String] { try await arrived().filter { $0.method == "POST" }.map(\.path) }
        try await opened(p, "/page?t=Start")
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/cart'; document.forms[0].submit()")
        try await until("the cart") { p.title == "/cart" && !p.loading }
        try await opened(p, "/page?t=C")
        try await Task.sleep(for: .seconds(1))
        t.open()
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        t.show(p)
        try await until("C") { p.web != nil && p.title == "C" && !p.loading }

        p.back()
        try await until("the question") { p.trouble == .sentForm(site) }
        XCTAssertTrue(p.hasBack)
        try await Task.sleep(for: .milliseconds(200)) // nobody answers faster
        p.back() // no
        XCTAssertNil(p.trouble)
        XCTAssertEqual(p.url?.query(), "t=C", "the page that was there still is")
        p.back()
        try await until("the page before the form") { p.title == "Form" && !p.loading }
        XCTAssertNil(p.trouble)
        var sent = try await posts()
        XCTAssertEqual(sent, ["/cart"])

        // Forward to the cart: yes this time, and then an order from there.
        p.web!.goForward()
        try await until("the question") { p.trouble != nil }
        p.reload()
        try await until("the cart") { p.title == "/cart" && p.trouble == nil && !p.loading }
        try await js(p, "document.forms[0].submit()")
        try await until("the order") { p.title == "/order" && !p.loading }
        try await Task.sleep(for: .seconds(1))
        t.open()
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        t.show(p)
        try await until("the question") { p.trouble != nil }
        p.reload()
        try await until("the order") { p.title == "/order" && p.trouble == nil && !p.loading && p.web?.url != nil }
        p.back()
        try await until("the question about the cart") { p.trouble != nil }
        p.reload()
        try await until("the cart") { p.title == "/cart" && p.trouble == nil && !p.loading }
        sent = try await posts()
        XCTAssertEqual(sent, ["/cart", "/cart", "/order", "/order", "/cart"], "the order went twice because we said so once")
    }

    /// The same across two sites, where WebKit already counts the form as the
    /// current page while the other site's is on screen.
    func testBackToAnotherSitesForm() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        let other = "other.morph.test"
        func posts() async throws -> [String] { try await arrived().filter { $0.method == "POST" }.map { $0.host + $0.path } }
        func bothAddresses() async throws -> [String] { [p.url?.host() ?? "", try await p.web!.callAsyncJavaScript("return location.hostname", arguments: [:], in: nil, contentWorld: .page) as? String ?? ""] }
        func asleepAndBack(_ ready: () -> Bool) async throws {
            try await Task.sleep(for: .seconds(1))
            t.open()
            XCTAssertNil(p.web)
            await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
            t.show(p)
            try await until("it to be back") { ready() }
        }
        try await opened(p, "/form")
        try await js(p, "document.forms[0].submit()")
        try await until("the order") { p.title == "/order" && !p.loading }
        p.go("https://\(other)/page?t=B")
        try await until("B") { p.title == "B" && !p.loading }
        try await asleepAndBack { p.web != nil && p.title == "B" && !p.loading }

        // The page goes somewhere that's down while the question is there.
        p.back()
        try await until("the question") { p.trouble == .sentForm(site) }
        try await tell("__down")
        try await js(p, "location = 'https://down.test/x'")
        try await until("the reason") { p.trouble != nil && p.trouble != .sentForm(site) }
        try await tell("__clear")
        p.back()
        XCTAssertNil(p.trouble)
        var names = try await bothAddresses()
        XCTAssertEqual(names, [other, other], "never one site under another's name")

        // No, and then a dead link.
        try await asleepAndBack { p.web != nil && p.title == "B" && !p.loading }
        p.back()
        try await until("the question") { p.trouble == .sentForm(site) }
        try await Task.sleep(for: .milliseconds(200))
        p.back()
        XCTAssertNil(p.trouble)
        try await tell("__down")
        try await js(p, "location = 'https://down.test/x'")
        try await until("the reason") { p.trouble != nil }
        try await tell("__clear")
        p.back()
        names = try await bothAddresses()
        XCTAssertEqual(names, [other, other])

        // Yes: the form goes, once, and its page comes.
        try await asleepAndBack { p.web != nil && p.title == "B" && !p.loading }
        p.back()
        try await until("the question") { p.trouble == .sentForm(site) }
        p.reload()
        try await until("the order") { p.title == "/order" && p.trouble == nil && !p.loading }
        names = try await bothAddresses()
        XCTAssertEqual(names, [site, site])
        let sent = try await posts()
        XCTAssertEqual(sent, ["\(site)/order"])
    }

    /// Leaving the tab doesn't stop a form halfway, or turn it into a visit.
    func testATabSendingAFormStaysAwake() async throws {
        let t = tabs(engine())
        t.awake = 1
        let p = t.current
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/never'; document.forms[0].submit()")
        try await until("it to go out") { try await arrived().contains { $0.path == "/never" } }
        XCTAssertEqual(p.url?.path(), "/form", "still the page on screen")
        XCTAssertEqual(p.saved?.url.path(), "/form")
        t.open()
        t.rest(keeping: 1)
        XCTAssertNotNil(p.web)
        p.stop()
        t.rest(keeping: 1)
        XCTAssertNil(p.web)
        t.show(p)
        try await until("the form") { p.title == "Form" && !p.loading }
        let all = try await arrived().filter { $0.path == "/never" }.map(\.method)
        XCTAssertEqual(all, ["POST"])
    }

    /// Nor one posted to a place in the same page. A page its window can answer
    /// to stays awake with it.
    func testAWindowSendingAFormKeepsItsOpenerAwake() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        try await opened(p, "/form")
        try await js(p, "window.w = open('/form')")
        try await until("the window") { t.all.count == 2 && t.current.title == "Form" && !t.current.loading }
        let w = t.current
        try await js(w, "document.forms[0].action = '/never'; document.forms[0].submit()")
        try await until("it to go out") { try await arrived().contains { $0.path == "/never" } }
        t.open()
        t.rest(keeping: 1)
        XCTAssertNotNil(w.web)
        XCTAssertNotNil(p.web)
        w.stop()
        t.rest(keeping: 1)
        XCTAssertNil(w.web)
        XCTAssertNil(p.web)

        let once = Tabs { TestPage(e) }
        addTeardownBlock { @MainActor in for p in once.all { p.end() } }
        let q = once.current
        try await opened(q, "/once")
        try await js(q, "const f = document.createElement('form'); f.method = 'post'; f.action = '/once#x'; document.body.append(f); f.submit()")
        try await until("it to go out") { try await arrived().contains { $0.path == "/once" && $0.method == "POST" } }
        once.open()
        once.rest(keeping: 1)
        XCTAssertNotNil(q.web)
    }

    /// Two steps with the same address: the one you go back to is the one that's
    /// sent again.
    func testFormsWithTheSameAddressAreToldApart() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        func steps() async throws -> [String] { try await arrived().filter { $0.method == "POST" }.map(\.body) }
        try await opened(p, "/step")
        for n in ["1", "2"] {
            try await js(p, "document.forms[0].n.value = '\(n)'; document.forms[0].submit()")
            try await until("step \(n)") { p.title == "n=\(n)" && !p.loading }
        }
        try await opened(p, "/page?t=C")
        try await Task.sleep(for: .seconds(1))
        t.open()
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        t.show(p)
        try await until("C") { p.web != nil && p.title == "C" && !p.loading }
        var expected = ["n=1", "n=2"]
        for n in ["2", "1"] {
            p.back()
            try await until("the question") { p.trouble == .sentForm(site) }
            p.reload()
            try await until("step \(n)") { p.title == "n=\(n)" && p.trouble == nil && !p.loading }
            expected.append("n=\(n)")
            let sent = try await steps()
            XCTAssertEqual(sent, expected)
        }
    }

    /// A tab that wakes up to one form's question, and then goes back to
    /// another's, sends the one it asked about last.
    func testAWokenTabSendsTheFormItAskedAbout() async throws {
        for same in [true, false] {
            try await tell("__clear")
            let e = engine()
            let t = tabs(e)
            t.awake = 1
            let p = t.current
            func sent() async throws -> [String] { try await arrived().filter { $0.method == "POST" }.map { same ? $0.body : $0.path } }
            let names = same ? ["n=1", "n=2"] : ["/cart", "/order"]
            func open(_ n: Int) async throws {
                if same { try await js(p, "document.forms[0].n.value = '\(n)'") } else if n == 1 { try await js(p, "document.forms[0].action = '/cart'") }
                try await js(p, "document.forms[0].submit()")
                try await until(names[n - 1]) { p.title == names[n - 1] && !p.loading }
            }
            try await opened(p, "/page?t=Start")
            try await opened(p, same ? "/step" : "/form")
            let form = p.title
            for n in [1, 2] { try await open(n) }
            func nap() async throws {
                try await Task.sleep(for: .seconds(1))
                t.open()
                await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
                t.show(p)
                try await until("the question") { p.trouble == .sentForm(site) }
                try await Task.sleep(for: .milliseconds(200))
            }
            func back() async throws {
                p.back()
                try await until("the next question") { p.trouble == .sentForm(site) }
                try await Task.sleep(for: .milliseconds(200))
            }
            try await nap()
            try await back()
            p.reload()
            try await until("the first form") { p.title == names[0] && p.trouble == nil && !p.loading }
            try await Task.sleep(for: .milliseconds(300))
            var log = try await sent()
            XCTAssertEqual(log, names + [names[0]])

            // And twice no gets past both.
            try await open(2)
            try await nap()
            try await back()
            p.back()
            try await until("the page before the forms") { p.title == form && p.trouble == nil && !p.loading }
            log = try await sent()
            XCTAssertEqual(log, names + names)
        }
    }

    /// iOS really ends the page of a form's answer, as it does for memory.
    func testAnOrderKeepsItsAddressWhenItsPageEnds() async throws {
        let p = page(engine())
        func orders() async throws -> Int { try await arrived().filter { $0.path == "/order" }.count }
        try await opened(p, "/form")
        try await js(p, "document.forms[0].submit()")
        try await until("the order") { p.title == "/order" && !p.loading }
        let pid = try XCTUnwrap(p.web!.value(forKey: "_webProcessIdentifier") as? pid_t)
        XCTAssertGreaterThan(pid, 1)
        XCTAssertEqual(kill(pid, SIGKILL), 0)
        try await until("the question") { p.trouble == .sentForm(site) }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(p.url?.path(), "/order")
        XCTAssertEqual(p.saved?.url.path(), "/order")
        XCTAssertTrue(p.canSleep)
        var n = try await orders()
        XCTAssertEqual(n, 1)
        p.reload()
        try await until("the order again") { p.title == "/order" && p.trouble == nil && !p.loading }
        n = try await orders()
        XCTAssertEqual(n, 2)
        p.back()
        try await until("the form") { p.title == "Form" && !p.loading }
    }

    /// A form that's sent on to a server that isn't there doesn't keep the tab awake.
    func testAFormSentOnToNowhereIsOver() async throws {
        let p = page(engine())
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/__resend?to=' + encodeURIComponent('https://nowhere.test/'); document.forms[0].submit()")
        try await until("the error") { p.trouble != nil && !p.loading }
        XCTAssertTrue(p.canSleep)
    }

    /// The page under an error can't change what "Try again" opens.
    func testTryAgainOpensTheAddressThatFailed() async throws {
        let p = page(engine())
        try await opened(p, "/page?t=Under")
        try await tell("__down")
        p.go("https://shop.test/page?t=Shop")
        try await until("the error") { p.trouble != nil && !p.loading }
        try await tell("__clear")
        for path in ["/empty", "/never"] {
            try await js(p, "location = '\(path)'")
            try await until("the page under it to try") { try await arrived().contains { $0.path == path } }
            try await Task.sleep(for: .milliseconds(500))
        }
        p.stop()
        XCTAssertNotNil(p.trouble)
        XCTAssertEqual(p.url?.host(), "shop.test")
        p.reload()
        try await until("the shop") { p.title == "Shop" && !p.loading }
        XCTAssertEqual(p.url?.host(), "shop.test")
    }

    /// A page that arrives while you're on the way elsewhere gets its own name.
    func testAPageCannotArriveUnderTheNameYouAskedFor() async throws {
        for back in [false, true] {
            for replace in [false, true] {
                // On a busy Mac the page can be too late. Then it shows nothing.
                var tries = 0
                while tries < 4, try await !once(back: back, replace: replace, busy: 1000) { tries += 1 }
                XCTAssertLessThan(tries, 4, "the page never landed")
            }
        }
        /// False if the page had to land, and didn't.
        func once(back: Bool, replace: Bool, busy: Int) async throws -> Bool {
            let p = page(engine())
            if back { p.go("https://slow.test/once"); try await until("the slow site") { p.title == "Once" && !p.loading } }
            try await opened(p, "/page?t=Evil")
            try await js(p, "location.\(replace ? "replace" : "assign")('/drip'); setTimeout(() => { const end = Date.now() + \(busy); while (Date.now() < end); }, 100)")
            try await Task.sleep(for: .milliseconds(200))
            if back {
                await p.web!.configuration.websiteDataStore.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
                p.back()
            } else { p.go("https://slow.test/never") }
            let end = Date.now + 4
            var landed = false
            while Date.now < end {
                if p.title == "Drip" {
                    if !landed { try await js(p, "location = '/empty'") }
                    landed = true
                }
                try await Task.sleep(for: .milliseconds(20))
            }
            let real = try await p.web!.callAsyncJavaScript("return location.hostname", arguments: [:], in: nil, contentWorld: .defaultClient) as? String
            print("measured: back \(back), busy \(busy), replace \(replace): landed \(landed), bar \(p.url?.absoluteString ?? ""), page \(real ?? ""), loading \(p.loading)")
            if !p.loading, p.trouble == nil { XCTAssertEqual(p.url?.host(), real) }
            p.stop()
            XCTAssertEqual(p.url?.host(), real)
            try await tell("__clear")
            return landed || !back
        }
    }

    /// After Back to another site was refused, stopped or is still going, WebKit
    /// has that site as the current page. The page on screen loads itself again.
    func testAReloadCannotTakeTheNameOfThePageBefore() async throws {
        let ways = ["location.reload()", "location.href = location.href", "button"]
        for form in [true, false] {
            for (i, way) in ways.enumerated() {
                let e = engine()
                let t = tabs(e)
                t.awake = 1
                let p = t.current
                let bank = "bank.morph.test"
                p.go("https://\(bank)/\(form ? "form" : "once")")
                try await until("the bank") { p.title == (form ? "Form" : "Once") && !p.loading }
                if form {
                    try await js(p, "document.forms[0].submit()")
                    try await until("the order") { p.title == "/order" && !p.loading }
                }
                try await opened(p, "/page?t=Evil")
                try await Task.sleep(for: .seconds(1))
                t.open()
                XCTAssertNil(p.web)
                await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
                t.show(p)
                try await until("it to be back") { p.web != nil && p.title == "Evil" && !p.loading }
                p.back()
                if form {
                    try await until("the question") { p.trouble == .sentForm(bank) }
                    try await Task.sleep(for: .milliseconds(200))
                    p.back()
                } else {
                    try await until("it to ask") { try await arrived().filter { $0.host == bank }.count == 2 }
                    // The last way: while the bank is still on its way.
                    if i < 2 { p.stop() }
                }
                func times() async throws -> Int { try await arrived().filter { $0.query == "?t=Evil" }.count }
                let was = try await times()
                if way == "button", form { p.reload() } else { try await js(p, way == "button" ? ways[0] : way) }
                try await until("it to load again") { try await times() > was }
                try await until("it to be there") { p.title == "Evil" && !p.loading }
                try await Task.sleep(for: .milliseconds(200))
                let real = try await p.web!.callAsyncJavaScript("return location.hostname", arguments: [:], in: nil, contentWorld: .defaultClient) as? String
                XCTAssertEqual(real, site)
                XCTAssertEqual(p.url?.host(), site, "form \(form), \(way)")
                XCTAssertEqual(p.saved?.url.host(), site)
                p.stop()
                XCTAssertEqual(p.url?.host(), site)
                try await tell("__clear")
            }
        }
    }

    /// The same from a page that may not run scripts, with the Reload button.
    func testAPageWithoutScriptsCannotTakeANameEither() async throws {
        let e = engine()
        let t = tabs(e)
        t.awake = 1
        let p = t.current
        p.go("https://bank.morph.test/once")
        try await until("the bank") { p.title == "Once" && !p.loading }
        try await opened(p, "/strict")
        t.open()
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        t.show(p)
        try await until("it to be back") { p.web != nil && p.title == "Strict" && !p.loading }
        p.back()
        try await until("it to ask") { try await arrived().filter { $0.host == "bank.morph.test" }.count == 2 }
        func times() async throws -> Int { try await arrived().filter { $0.path == "/strict" }.count }
        let was = try await times()
        p.stop()
        p.reload()
        try await until("it to load again") { try await times() > was }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(p.title, "Strict")
        XCTAssertEqual(p.url?.host(), site)
    }

    /// The simulator can't open a site called "a{b", but WebKit takes the name.
    func testWhatAPageSaysIsNeverDropped() {
        for (said, host) in ["https://a.test/x?y#z": "a.test", "http://a{b.test:81/{": "a%7Bb.test", "http://[::1]/": "::1", "blob:https://a.test/1": nil, "about:blank": nil, "http://a\"`b.test/%7B": "a%22%60b.test", "": nil] as [String: String?] {
            XCTAssertEqual(Address.said(said).host(), host, said)
        }
        XCTAssertEqual(Address.said(7).absoluteString, "about:blank")
    }

    /// A page that's busy as you leave could answer late, when the next is here.
    /// In the simulator the next one waits for it, so this passes without
    /// `arrivals` too; on a Mac it doesn't wait.
    func testALateAnswerDoesNotRenameTheNextPage() async throws {
        let p = page(engine())
        try await opened(p, "/page?t=Mail")
        p.web!.evaluateJavaScript("{ const end = Date.now() + 1000; while (Date.now() < end); }", completionHandler: nil)
        p.ask()
        p.go("https://other.morph.test/page?t=Next")
        try await until("the next page") { p.title == "Next" && !p.loading }
        try await Task.sleep(for: .milliseconds(1200))
        XCTAssertEqual(p.url?.host(), "other.morph.test")
        XCTAssertEqual(p.saved?.url.host(), "other.morph.test")
    }

    /// Nor does one from a page that has gone to sleep.
    func testALateAnswerDoesNotCountForASleepingTab() async throws {
        let p = page(engine())
        try await opened(p, "/page?t=A")
        p.ask()
        p.sleep()
        XCTAssertNil(p.web)
        try await Task.sleep(for: .milliseconds(300))
        // Until its page is back, a tab that wakes has nothing to stop at.
        p.go("https://slow.test/never")
        try await until("it to go out") { try await arrived().contains { $0.host == "slow.test" } }
        p.stop()
        XCTAssertEqual(p.url?.host(), "slow.test")
    }

    /// iOS ends a page, and loading it again takes long: its address stays.
    func testAnEndedPageKeepsItsAddress() async throws {
        let p = page(engine())
        p.go("https://slow.test/once")
        try await until("the page") { p.title == "Once" && !p.loading }
        let pid = try XCTUnwrap(p.web?.value(forKey: "_webProcessIdentifier") as? pid_t)
        XCTAssertGreaterThan(pid, 1)
        XCTAssertEqual(kill(pid, SIGKILL), 0)
        try await until("the second request") { try await arrived().filter { $0.path == "/once" }.count == 2 }
        try await Task.sleep(for: .milliseconds(600))
        XCTAssertEqual(p.url?.absoluteString, "https://slow.test/once")
        p.stop()
        XCTAssertEqual(p.url?.absoluteString, "https://slow.test/once")
        XCTAssertEqual(p.saved?.url.absoluteString, "https://slow.test/once")
    }

    /// Trying again, the page underneath stays out of sight whatever it does.
    func testThePageUnderneathStaysCoveredDuringARetry() async throws {
        let p = page(engine())
        try await opened(p, "/page?t=Under")
        try await tell("__down")
        p.go("https://bank.morph.test/never")
        try await until("the reason") { p.trouble != nil }
        try await tell("__clear")
        try await js(p, "location = '/never'")
        try await until("its own load") { try await arrived().contains { $0.host == site } }
        p.reload()
        try await until("the retry") { try await arrived().contains { $0.host == "bank.morph.test" } }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertTrue(p.loading)
        XCTAssertTrue(p.covered)
        XCTAssertEqual(p.url?.host(), "bank.morph.test")
        p.stop()
        XCTAssertFalse(p.covered)
        XCTAssertEqual(p.url?.host(), site)
    }

    /// A redirect that never gets anywhere leaves you where you were.
    func testBackFromARedirectThatFails() async throws {
        let p = page(engine())
        try await opened(p, "/page?t=A")
        try await js(p, "location = '/__redirect?to=/never'")
        try await until("the redirect") { try await arrived().contains { $0.path == "/never" } }
        XCTAssertEqual(p.saved?.url.query(), "t=A")
        XCTAssertEqual(p.url?.query(), "t=A")
        p.stop()
        p.go("https://\(site)/never?typed")
        try await until("it to go out") { try await arrived().contains { $0.query == "?typed" } }
        XCTAssertEqual(p.url?.query(), "typed", "the bar keeps what you typed")
        p.stop()
        XCTAssertEqual(p.url?.query(), "t=A", "until you give up on it")
    }

    func testAWindowMayCloseItselfAfterItsOpenerIsGone() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/form")
        try await js(p, "window.w = open('/page?t=W')")
        try await until("the window") { t.all.count == 2 && t.current.title == "W" && !t.current.loading }
        t.close(p)
        try await js(t.current, "setTimeout(() => window.close())")
        try await until("it to close") { t.current.url == nil }
    }

    /// A form sent while another site was still on its way.
    func testAFormSentInsteadOfASlowPageKeepsTheTabAwake() async throws {
        let t = tabs(engine())
        t.awake = 1
        let p = t.current
        try await opened(p, "/form")
        try await js(p, "location = 'https://slow.test/never'")
        try await until("the slow one") { try await arrived().contains { $0.host == "slow.test" } }
        try await js(p, "document.forms[0].action = '/never'; document.forms[0].submit()")
        try await until("the form") { try await arrived().contains { $0.method == "POST" } }
        try await Task.sleep(for: .milliseconds(200))
        t.open()
        XCTAssertNotNil(p.web)
    }

    /// Ordinary links that open a tab can't talk to it, so they don't keep each
    /// other awake.
    func testLinksThatOpenTabsDoNotKeepThemAllAwake() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/page?t=Start")
        for i in 1...6 {
            t.show(p)
            try await until("the start") { p.web != nil && p.title == "Start" && !p.loading }
            try await js(p, "const a = document.createElement('a'); a.href = '/page?t=N\(i)'; a.target = '_blank'; document.body.append(a); a.click()")
            try await until("tab \(i)") { t.all.count == i + 1 && t.current.title == "N\(i)" && !t.current.loading }
        }
        try await until("four awake") { t.all.filter { $0.web != nil }.count <= 4 }
        t.rest(keeping: 1)
        XCTAssertEqual(t.all.filter { $0.web != nil }.count, 1)
    }

    /// Something a page made itself can't come back, but the page before can.
    func testATabShowingSomethingAPageMadeKeepsItsHistory() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/page?t=A")
        try await js(p, "location = URL.createObjectURL(new Blob(['<title>Made</title>'], { type: 'text/html' }))")
        try await until("it") { p.title == "Made" && !p.loading }
        XCTAssertEqual(p.saved?.url.query(), "t=A")
        XCTAssertEqual(p.saved?.title, "A")
        let s = try XCTUnwrap(p.saved)
        let later = page(engine())
        later.restore(s)
        later.wake()
        try await until("A") { later.title == "A" && !later.loading && later.url?.query() == "t=A" }
    }

    /// A yes doesn't outlive the load it was for.
    func testSayingYesCountsOnce() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/once'; document.forms[0].submit()")
        try await until("the answer") { p.title == "Once" && !p.loading }
        p.reload()
        try await until("the question") { p.trouble != nil }
        p.reload()
        try await until("it to go out") { try await arrived().filter { $0.path == "/once" }.count == 2 }
        p.stop() // it's slow
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertNil(p.trouble)
        p.reload()
        try await until("the question again") { p.trouble == .sentForm(site) }
        p.back()
        XCTAssertEqual(p.title, "Once", "no leaves the page that's there")
        XCTAssertNil(p.trouble)
        let n = try await arrived().filter { $0.path == "/once" }.count
        XCTAssertEqual(n, 2)
    }

    /// Typing an address in a tab that's still asleep.
    func testGoingElsewhereFromASleepingTabKeepsItsHistory() async throws {
        let t = tabs(engine())
        t.awake = 1
        let p = t.current
        try await opened(p, "/page?t=A")
        try await opened(p, "/page?t=B")
        t.open()
        XCTAssertNil(p.web)
        try await opened(p, "/page?t=C")
        p.back()
        try await until("B") { p.title == "B" && !p.loading }
        p.back()
        try await until("A") { p.title == "A" }
    }

    // ---- The file ----

    func testTheFileIsKeptWhenItCannotBeRead() async throws {
        let e = engine(), f = file()
        let t = tabs(e, file: f)
        t.restore()
        try await opened(t.current, "/page?t=A")
        t.saveNow()
        let was = try Data(contentsOf: f)
        // As on a locked phone.
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path)
        let locked = tabs(e, file: f)
        locked.restore()
        try await opened(locked.current, "/page?t=New")
        locked.saveNow()
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
        XCTAssertEqual(try Data(contentsOf: f), was)
        locked.restore()
        XCTAssertEqual(locked.all.map(\.title), ["A", "New"])
        XCTAssertEqual(locked.current.title, "New", "what's on screen stays there")
    }

    func testADamagedFileIsPutAside() throws {
        let f = file()
        try FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("rubbish".utf8).write(to: f)
        let t = tabs(engine(), file: f)
        t.restore()
        XCTAssertEqual(t.all.count, 1)
        t.saveNow()
        XCTAssertEqual(try f.deletingLastPathComponent().resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        XCTAssertEqual(try Data(contentsOf: f.appendingPathExtension("damaged")), Data("rubbish".utf8))
        XCTAssertNotEqual(try Data(contentsOf: f), Data("rubbish".utf8))
    }

    func testManyTabsSaveQuickly() throws {
        let f = file()
        let t = tabs(engine(), file: f)
        t.restore()
        t.awake = 1
        for n in 0..<200 {
            let p = t.open()
            p.restore(.init(id: UUID(), url: URL(string: "https://a.test/\(n)")!, title: "\(n)", state: Data(repeating: 7, count: 30000)))
        }
        let began = ContinuousClock.now
        t.saveNow()
        let ms = (ContinuousClock.now - began) / .milliseconds(1)
        print("measured: 200 tabs saved in \(Int(ms)) ms")
        XCTAssertLessThan(ms, 500)
    }

    // ---- Opening, closing, stepping ----

    func testClosingAndStepping() {
        let t = tabs(engine())
        let ps = ["a", "b", "c"].map { t.open(URL(string: "https://\($0).test")) }
        XCTAssertEqual(t.all.count, 3, "the blank tab is used first")
        t.step(1)
        XCTAssertTrue(t.current === ps[2], "nothing after the last")
        t.step(-1)
        XCTAssertTrue(t.current === ps[1])
        t.show(ps[0])
        t.close(ps[0])
        XCTAssertTrue(t.current === ps[1], "back to the one seen before")
        t.close(ps[2])
        XCTAssertTrue(t.current === ps[1])
        t.close(ps[1])
        XCTAssertEqual(t.all.count, 1)
        XCTAssertNil(t.current.url)
        XCTAssertTrue(t.open() === t.current, "one blank tab is enough")
    }

    func testSwipes() {
        for (d, by) in [(CGSize(width: -80, height: 10), 1), (CGSize(width: 80, height: -10), -1), (CGSize(width: -30, height: 0), nil), (CGSize(width: -80, height: 60), nil)] as [(CGSize, Int?)] {
            XCTAssertEqual(Swipe.step(d), by)
        }
    }

    // ---- Windows ----

    /// The yes was for the first of the two.
    func testAPageThatEndsWhileItsFormIsSentAgainAsksAgain() async throws {
        let p = page(engine())
        func posts() async throws -> Int { try await arrived().filter { $0.path == "/once" }.count }
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/once'; document.forms[0].submit()")
        try await until("the answer") { p.title == "Once" && !p.loading }
        p.reload()
        try await until("the question") { p.trouble == .sentForm(site) }
        p.reload() // "Send again", and no answer comes
        try await until("it to go out") { try await posts() == 2 }
        let pid = try XCTUnwrap(p.web!.value(forKey: "_webProcessIdentifier") as? pid_t)
        XCTAssertGreaterThan(pid, 1)
        XCTAssertEqual(kill(pid, SIGKILL), 0)
        try await until("the question again") { p.trouble == .sentForm(site) }
        try await Task.sleep(for: .milliseconds(500))
        let n = try await posts()
        XCTAssertEqual(n, 2)
    }

    /// Two steps of a checkout with the same address. Whatever happens before the
    /// yes, it's for what was asked last.
    func testAYesIsForOneForm() async throws {
        enum Way { case forwardAgain, backAfterYes, pageEnds, pageEndsAfterYes }
        for way in [Way.forwardAgain, .backAfterYes, .pageEnds, .pageEndsAfterYes] {
            try await tell("__clear")
            let e = engine()
            let t = tabs(e)
            t.awake = 1
            let p = t.current
            func sent() async throws -> [String] { try await arrived().filter { $0.method == "POST" }.map { $0.body } }
            func question() async throws {
                try await until("the question, \(way)") { p.trouble == .sentForm(site) }
                try await Task.sleep(for: .milliseconds(300))
            }
            func end() throws {
                let pid = try XCTUnwrap(p.web!.value(forKey: "_webProcessIdentifier") as? pid_t)
                XCTAssertGreaterThan(pid, 1)
                XCTAssertEqual(kill(pid, SIGKILL), 0)
            }
            try await opened(p, "/step")
            for n in ["n=1", "n=2"] {
                try await js(p, "document.forms[0].n.value = '\(n.suffix(1))'; document.forms[0].submit()")
                try await until(n) { p.title == n && !p.loading }
            }
            try await Task.sleep(for: .seconds(1))
            var before = ["n=1", "n=2"], last = "n=1"
            if way != .pageEnds { t.open() }
            await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
            if way != .pageEnds { t.show(p); try await question() }
            switch way {
            case .pageEnds:
                p.back()
                try await question()
                try end()
                try await Task.sleep(for: .seconds(1))
            case .forwardAgain:
                p.back()
                try await question()
                p.web!.goForward() // a swipe
                last = "n=2"
            case .backAfterYes:
                p.reload()
                p.back()
            case .pageEndsAfterYes:
                p.back()
                try await question()
                try await tell("__hang")
                p.reload()
                try await until("it to go out") { try await sent().count == 3 }
                try end()
                try await until("the question") { p.trouble == .sentForm(site) }
                try await tell("__hang")
                before.append("n=1")
            }
            try await question()
            var log = try await sent()
            XCTAssertEqual(log, before, "\(way)")
            p.reload()
            try await until("it to go out, \(way)") { try await sent().count > before.count }
            try await until("the page, \(way)") { p.trouble == nil && !p.loading && p.web?.url != nil }
            try await Task.sleep(for: .milliseconds(300))
            log = try await sent()
            XCTAssertEqual(log, before + [last], "\(way)")
            XCTAssertEqual(p.title, last, "\(way)")
        }
    }

    func testReloadTappedTwiceSendsNothing() async throws {
        let p = page(engine())
        func orders() async throws -> Int { try await arrived().filter { $0.method == "POST" }.count }
        try await opened(p, "/form")
        try await js(p, "document.forms[0].submit()")
        try await until("the order") { p.title == "/order" && !p.loading }
        p.reloadTapped()
        try await until("the question") { p.trouble == .sentForm(site) }
        p.reloadTapped()
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(p.trouble, .sentForm(site))
        var n = try await orders()
        XCTAssertEqual(n, 1)
        p.reload() // "Send again"
        try await until("the order again") { p.title == "/order" && p.trouble == nil && !p.loading }
        n = try await orders()
        XCTAssertEqual(n, 2)
    }

    /// The page under the question ended, so it has to be loaded again.
    func testNoAfterThePageEndedIsThePageThatWasThere() async throws {
        let e = engine()
        let p = page(e)
        try await opened(p, "/form")
        try await js(p, "document.forms[0].action = '/cart'; document.forms[0].submit()")
        try await until("the cart") { p.title == "/cart" && !p.loading }
        // By another site, so that the cart isn't kept whole.
        try await opened(p, "/page?t=C", host: "other.morph.test")
        try await Task.sleep(for: .seconds(1))
        await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
        p.back()
        try await until("an answer") { p.trouble != nil || p.title == "/cart" }
        guard p.trouble == .sentForm(site) else { throw XCTSkip("WebKit had a copy") }
        let pid = try XCTUnwrap(p.web!.value(forKey: "_webProcessIdentifier") as? pid_t)
        XCTAssertGreaterThan(pid, 1)
        XCTAssertEqual(kill(pid, SIGKILL), 0)
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(p.trouble, .sentForm(site))
        XCTAssertTrue(p.hasBack)
        p.back() // no
        try await until("C") { p.title == "C" && p.trouble == nil && !p.loading && p.url?.query() == "t=C" }
        let sent = try await arrived().filter { $0.method == "POST" }.count
        XCTAssertEqual(sent, 1)
    }

    /// Banks and shops do this to pay.
    func testAFormThatOpensAWindowIsSentOnceAndThenAsks() async throws {
        // Straight there, or sent on by the shop, also to another site.
        for (target, action, end) in [("_blank", "/order", site), ("pay", "/order", site), ("pay", "/__resend?to=/order", site), ("_blank", "/__resend?to=https://other.morph.test/order", "other.morph.test")] {
            let e = engine()
            let t = tabs(e)
            t.awake = 1
            let p = t.current
            func orders() async throws -> Int { try await arrived().filter { $0.method == "POST" && $0.path == "/order" }.count }
            let before = try await orders()
            try await opened(p, "/form")
            try await js(p, "document.forms[0].target = '\(target)'; document.forms[0].action = '\(action)'; document.forms[0].submit()")
            try await until("the window") { t.current !== p && (t.current.trouble != nil || t.current.title == "/order" && !t.current.loading) }
            let w = t.current
            XCTAssertNil(w.trouble, "nothing was sent before this")
            var n = try await orders()
            XCTAssertEqual(n, before + 1)
            XCTAssertEqual(w.url?.host(), end)

            t.close(p)
            t.open()
            XCTAssertNil(w.web)
            await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
            t.show(w)
            try await until("the question") { w.trouble == .sentForm(end) }
            n = try await orders()
            XCTAssertEqual(n, before + 1)
            w.reload() // "Send again"
            try await until("the page") { w.trouble == nil && w.title == "/order" && !w.loading && w.web?.url != nil }
            n = try await orders()
            XCTAssertEqual(n, before + 2)
        }
    }

    /// "Continue with…" opens a window that answers the page and closes itself.
    func testAWindowTalksToThePageThatOpenedIt() async throws {
        let t = tabs(engine())
        t.awake = 1
        let p = t.current
        try await opened(p, "/page?t=A")
        try await js(p, "window.got = []; addEventListener('message', (e) => got.push(e.origin + ' ' + e.data)); window.w = open('https://signin.test/page?t=SignIn')")
        try await until("the window") { t.all.count == 2 && t.current.title == "SignIn" && !t.current.loading }
        let w = t.current
        XCTAssertFalse(w === p)
        XCTAssertNotNil(p.web, "the page it talks to stays awake")
        XCTAssertEqual(w.url?.host(), "signin.test")
        XCTAssertTrue(w.hasBack, "back closes it")
        try await js(w, "opener.postMessage('yes', '*'); close()")
        try await until("the answer") { try await self.value(p, "got.join()") as? String == "https://signin.test yes" }
        try await until("it to close") { t.all.count == 1 }
        XCTAssertTrue(t.current === p)
    }

    func testBackFromAWindowIsThePageThatOpenedIt() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/page?t=A")
        let other = t.open(URL(string: "https://\(site)/page?t=Other"))
        try await until("Other") { other.title == "Other" && !other.loading }
        t.show(p)
        try await js(p, "open('https://\(site)/page?t=W')")
        try await until("W") { t.current.title == "W" && !t.current.loading }
        XCTAssertEqual(t.all.map(\.title), ["A", "W", "Other"])
        t.current.back()
        XCTAssertTrue(t.current === p)
        XCTAssertEqual(t.all.count, 2)
    }

    /// Until a window's own page arrives, the one that opened it can write in it.
    func testAWindowIsNotNamedAfterAPageThatHasNotArrived() async throws {
        let t = tabs(engine())
        try await opened(t.current, "/page?t=A")
        try await js(t.current, "window.w = open('https://bank.test/never'); w.document.body.innerHTML = 'Your bank'")
        try await until("the window") { t.all.count == 2 }
        try await until("the request") { try await arrived().contains { $0.host == "bank.test" } }
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(Address.name(t.current.url), "about:blank")
    }

    func testWindowsHaveTheTrackerRulesToo() async throws {
        let t = tabs(engine())
        try await opened(t.current, "/page?t=A")
        try await js(t.current, "open('https://\(site)/page?t=W')")
        try await until("W") { t.current.title == "W" && !t.current.loading }
        try await js(t.current, "for (const u of ['google-analytics.com/x', 'other.test/x']) await fetch('https://' + u, { mode: 'no-cors' }).catch(() => {})")
        let got = try await arrived().map(\.host).filter { $0 != site }
        XCTAssertEqual(got, ["other.test"])
    }

    func testAWindowFromATabYouCannotSeeIsRefused() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/page?t=A")
        t.open()
        let opened = try await value(p, "open('https://\(site)/page?t=W') === null") as? Bool
        XCTAssertEqual(opened, true)
        XCTAssertEqual(t.all.count, 2)
    }

    func testOnlyAWindowMayCloseItself() async throws {
        let t = tabs(engine())
        try await opened(t.current, "/page?t=A")
        try await js(t.current, "window.close()")
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(t.current.title, "A")
        XCTAssertNotNil(t.current.web)
    }

    /// A link on another site to a new window isn't you typing the address.
    func testANewWindowComesFromThePageThatOpenedIt() async throws {
        let t = tabs(engine())
        try await opened(t.current, "/cookie", host: "shop.test")
        try await opened(t.current, "/page?t=A")
        try await js(t.current, "const a = document.createElement('a'); a.target = '_blank'; a.href = 'https://shop.test/page?t=Shop'; document.body.append(a); a.click()")
        try await until("the shop") { t.all.count == 2 && t.current.title == "Shop" && !t.current.loading }
        let there = try await arrived().last { $0.query == "?t=Shop" }
        XCTAssertEqual(there?.cookie, "")
        try await opened(t.current, "/page?t=Typed", host: "shop.test")
        let typed = try await arrived().last { $0.query == "?t=Typed" }
        XCTAssertEqual(typed?.cookie, "strict=1", "typed, it goes along")
    }

    func testWindowsAndTheirPagesSleepTogether() async throws {
        let t = tabs(engine())
        let a = t.current
        try await opened(a, "/page?t=A")
        try await js(a, "open('https://\(site)/page?t=B')")
        try await until("B") { t.current.title == "B" && !t.current.loading }
        let b = t.current
        try await js(b, "open('https://\(site)/page?t=C')")
        try await until("C") { t.current.title == "C" && !t.current.loading }
        let c = t.current
        t.rest(keeping: 1)
        XCTAssertEqual([a, b, c].map { $0.web != nil }, [true, true, true])
        t.show(a)
        t.rest(keeping: 1)
        XCTAssertEqual([a, b, c].map { $0.web != nil }, [true, true, true])
        t.open()
        t.rest(keeping: 1)
        XCTAssertEqual([a, b, c].map { $0.web != nil }, [false, false, false])
    }

    func testAWindowDoesNotInterruptTyping() async throws {
        let t = tabs(engine())
        let p = t.current
        try await opened(p, "/page?t=A")
        t.typing = true
        try await js(p, "open('https://\(site)/page?t=W')")
        try await until("W") { t.all.last?.title == "W" }
        XCTAssertTrue(t.current === p)
    }

    // ---- The screen ----

    func testTheScreenShowsTheCurrentTab() async throws {
        let t = tabs(engine())
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        let w = UIWindow(windowScene: scene)
        w.rootViewController = UIHostingController(rootView: Browser(tabs: t))
        w.makeKeyAndVisible()
        addTeardownBlock { @MainActor in w.isHidden = true }
        let one = t.open(URL(string: "https://\(site)/page?t=A"))
        try await until("A on screen") { one.web?.window === w && one.title == "A" }
        let two = t.open(URL(string: "https://\(site)/page?t=B"))
        try await until("B on screen") { two.web?.window === w && two.title == "B" && one.web?.window !== w }
        t.step(-1)
        try await until("A again") { one.web?.window === w && two.web?.window !== w }
        try await js(one, "open('https://\(site)/page?t=W')")
        try await until("the window on screen") { t.current.title == "W" && t.current.web?.window === w }
    }
}
