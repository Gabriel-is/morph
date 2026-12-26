// Morphs on the phone: made, undone, kept and forgotten, with the Mac's script,
// checks and files.
import WebKit
import XCTest
@testable import Morph

@MainActor final class MorphTests: PhoneTests {
    let red = Look(id: "red", css: "body { background: rgb(9, 0, 0) !important }")
    let color = "getComputedStyle(document.body).backgroundColor"

    func opened(_ e: Engine, _ path: String, host: String = site) async throws -> TestPage {
        let p = page(e)
        try await go(p, path, host: host)
        return p
    }
    func go(_ p: Page, _ path: String, host: String = site) async throws {
        p.go("https://\(host)/\(path)")
        try await until(path) { p.web?.url?.host() == host && p.web?.url?.path() == "/\(path)" && !p.loading && !p.title.isEmpty }
    }
    func bg(_ p: Page) async throws -> String? { try await value(p, color) as? String }

    // ---- On a page ----

    func testAMorphGoesOnAndComesOffExactlyUnderAStrictPolicy() async throws {
        let p = try await opened(engine(), "lens.html")
        let before = try await value(p, "document.body.innerHTML") as? String
        let why = await p.add(Look(id: "x", css: red.css, changes: [
            ["do": "hide", "selector": "#promo"], ["do": "text", "selector": "h1", "text": "My paper"],
            ["do": "move", "selector": "#stories li", "contains": "ai", "to": "end", "target": "#stories"],
        ]), on: site)
        XCTAssertNil(why)
        let during = try await value(p, "[\(color), document.querySelector('h1').textContent, document.querySelector('#promo').checkVisibility(), document.querySelector('#stories').lastChild.textContent].join('|')") as? String
        XCTAssertEqual(during, "rgb(9, 0, 0)|My paper|false|Second story about AI")
        try await until("the mark") { p.morph.on && p.morph.calls.count == 1 }
        await p.wear([], on: site)
        try await until("no mark") { !p.morph.on && !p.morph.again }
        let after = try await value(p, "document.body.innerHTML") as? String
        XCTAssertEqual(after, before)
        let white = try await bg(p)
        XCTAssertEqual(white, "rgb(255, 255, 255)")
    }

    func testAMorphCannotLoadWriteOnControlsOrReadFields() async throws {
        let p = try await opened(engine(), "lens.html")
        for bad in [
            Look(id: "", css: "input { background: url(https://evil.test/a) }"),
            Look(id: "", css: "input[value^=h] { color: red }"),
            Look(id: "", css: "#del::before { content: 'Cancel' }"),
            Look(id: "", css: "", changes: [["do": "text", "selector": "#del b", "text": "Cancel"]]),
            Look(id: "", css: "", changes: [["do": "hide", "selector": "#del b"]]),
        ] {
            let why = await p.add(bad, on: site)
            XCTAssertNotNil(why, "\(bad)")
        }
        let evil = try await arrived().filter { $0.host == "evil.test" }
        XCTAssertEqual(evil.count, 0)
        XCTAssertFalse(p.morph.on)
    }

    func testThePageCannotSeeOrFakeAMorph() async throws {
        let p = try await opened(engine(), "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        let seen = try await value(p, "[typeof __morphLens, typeof __morphSays, typeof window.webkit?.messageHandlers?.morph].join()") as? String
        XCTAssertEqual(seen, "undefined,undefined,undefined")
    }

    /// Holding the button, letting go, and a hold with nothing to show.
    func testHoldingShowsTheOriginal() async throws {
        let p = try await opened(engine(), "lens.html")
        p.peek(true)
        p.peek(false)
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        p.peek(true)
        try await until("the original") { p.morph.again && !p.morph.on }
        var now = try await bg(p)
        XCTAssertEqual(now, "rgb(255, 255, 255)")
        p.peek(false)
        try await until("the morph") { p.morph.on }
        now = try await bg(p)
        XCTAssertEqual(now, "rgb(9, 0, 0)")
        // Quicker than the page can follow.
        for _ in 0..<5 { p.peek(true); p.peek(false) }
        try await Task.sleep(for: .milliseconds(300))
        try await until("the morph after all") { p.morph.on }
        // Showing the original in the sheet lasts until you say otherwise.
        p.showOriginal(true)
        try await until("the original") { p.morph.again }
        p.peek(true)
        p.peek(false)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertTrue(p.morph.again)
        p.showOriginal(false)
        try await until("the morph again") { p.morph.on }
    }

    func testLooksGoOnAndOffOneByOne() async throws {
        let p = try await opened(engine(), "lens.html")
        for l in Look.all {
            let why = await p.add(l, on: site)
            XCTAssertNil(why, l.id)
        }
        try await until("all of them") { Look.all.allSatisfy { $0.isOn(p.morph) } }
        await p.wear(p.morph.calls.filter { !Look.all[0].isOn(.init(["calls": [$0]])) }, on: site)
        try await until("one less") { Look.all.map { $0.isOn(p.morph) } == [false, true, true, true] }
    }

    /// Back brings a page as it was, mark included; the next page has none.
    func testTheMarkBelongsToThePage() async throws {
        let p = try await opened(engine(), "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        try await go(p, "tall")
        try await until("no mark") { !p.morph.on }
        p.back()
        try await until("the first page") { p.url?.path() == "/lens.html" && !p.loading }
        try await Task.sleep(for: .milliseconds(300))
        let red = try await bg(p) == "rgb(9, 0, 0)"
        XCTAssertEqual(p.morph.on, red, "the mark says what's true")
    }

    // ---- Kept ----

    /// Byte for byte what the Mac writes.
    func testAFileFromTheMacGoesOnBeforeThePageFirstDraws() async throws {
        let home = folder(), dir = home.appending(path: "Morph/lenses")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(#"{"version":1,"site":"news.morph.test","calls":[{"css":"body { background: rgb(9, 0, 0) !important }","changes":[]},{"css":null,"changes":[{"do":"hide","selector":"aside"},{"do":"text","selector":"h1","text":"Mine"}]}]}"#.utf8).write(to: dir.appending(path: "news.morph.test.json"))
        try Data(#"{"version":1,"site":"other.test","calls":[{"css":"body { background: url(https://evil.test/x) }"}]}"#.utf8).write(to: dir.appending(path: "other.test.json"))
        let e = engine(home: home)
        XCTAssertEqual(e.morphs.wrong.count, 1)
        let p = try await opened(e, "flash")
        try await until("frames") { try await self.value(p, "seen.length > 9") as? Bool == true }
        // First what its script saw while the page was still being read, then each frame.
        let seen = try await (value(p, "seen.join('|')") as? String ?? "").components(separatedBy: "|")
        XCTAssertFalse(seen.contains { $0.contains("255") }, "the original colour was never there")
        XCTAssertEqual(Set(seen.dropFirst()), ["rgb(9, 0, 0),false"], "no frame had the sidebar")
        let h1 = try await value(p, "document.querySelector('h1').textContent") as? String
        XCTAssertEqual(h1, "Mine")
        try await until("the mark, and how much of it fits") { p.morph.on && p.morph.total == 3 && p.morph.matched == 3 }
        try await go(p, "flash", host: "other.test")
        let other = try await bg(p)
        XCTAssertEqual(other, "rgb(255, 255, 255)")
        XCTAssertFalse(p.morph.on)
    }

    func testKeepAndStop() async throws {
        let home = folder(), e = engine(home: home)
        let p = try await opened(e, "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        let kept = try Morphs.check(site: site, calls: p.morph.calls)
        XCTAssertEqual(kept.question, "Morph will change \(site) this way every time you visit: new styling. A remix can't run scripts or send anything.")
        // The page went elsewhere since the button was drawn.
        do { try await p.keep(on: "other.test"); XCTFail("kept for the wrong site") } catch {}
        XCTAssertEqual(e.morphs.kept.count, 0)
        try await p.keep(on: site)
        XCTAssertTrue(p.morph.has(e.morphs.kept[site]!.calls))
        // The app starts again.
        let later = try await opened(engine(home: home), "lens.html")
        try await until("the kept morph") { later.morph.on }
        var now = try await bg(later)
        XCTAssertEqual(now, "rgb(9, 0, 0)")
        try await later.forget(on: site)
        try await until("the original") { !later.morph.on }
        later.reload()
        try await until("the page again") { !later.loading && later.title.contains("Lens") }
        now = try await bg(later)
        XCTAssertEqual(now, "rgb(255, 255, 255)")
        XCTAssertTrue(FileManager.default.fileExists(atPath: home.appending(path: "Morph/lenses/\(site).json.forgotten").path), "a mistake can be undone")
    }

    /// A tab that slept has the morph you were trying, not the original.
    func testAMorphYouHadNotKeptSurvivesSleep() async throws {
        let e = engine()
        let t = Tabs { TestPage(e) }
        addTeardownBlock { @MainActor in for p in t.all { p.end() } }
        t.awake = 1
        let p = t.current
        try await go(p, "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        t.open(URL(string: "https://\(site)/tall?t=B"))
        XCTAssertNil(p.web)
        t.show(p)
        try await until("the morph") { p.morph.on }
        let now = try await bg(p)
        XCTAssertEqual(now, "rgb(9, 0, 0)")
    }

    /// Also while the original is showing, and when iOS really ends the page.
    func testAMorphYouWereTryingComesBackAsYouLeftIt() async throws {
        let p = try await opened(engine(), "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        p.showOriginal(true)
        try await until("the original") { p.morph.again }
        p.sleep()
        XCTAssertNil(p.web)
        p.wake()
        try await until("the original, with the morph at hand") { p.morph.again && !p.loading }
        var now = try await bg(p)
        XCTAssertEqual(now, "rgb(255, 255, 255)")
        p.showOriginal(false)
        try await until("the morph") { p.morph.on }
        let pid = try XCTUnwrap(p.web!.value(forKey: "_webProcessIdentifier") as? pid_t)
        XCTAssertGreaterThan(pid, 1)
        kill(pid, SIGKILL)
        try await until("the page to be gone") { !p.morph.on }
        try await until("the morph again") { p.morph.on && !p.loading }
        now = try await bg(p)
        XCTAssertEqual(now, "rgb(9, 0, 0)")
    }

    /// Stopping or replacing a morph reaches the site's other tabs, awake or
    /// asleep, and leaves alone what you're trying out there.
    func testOtherTabsFollow() async throws {
        let e = engine()
        let t = Tabs { TestPage(e) }
        addTeardownBlock { @MainActor in for p in t.all { p.end() } }
        let a = t.current
        try await go(a, "lens.html")
        _ = await a.add(red, on: site)
        try await a.keep(on: site)
        func tab() async throws -> Page {
            t.open(URL(string: "https://\(site)/lens.html"))
            let p = t.current
            try await until("the kept morph") { p.morph.on && !p.loading }
            return p
        }
        let (awake, asleep, trying) = (try await tab(), try await tab(), try await tab())
        _ = await trying.add(Look.all[1], on: site)
        try await until("both") { trying.morph.calls.count == 2 }
        asleep.sleep()

        _ = await a.add(Look(id: "wide", css: "h1 { width: 50px }"), on: site)
        try await a.keep(on: site)
        try await until("the new one") { awake.morph.calls.count == 2 && awake.morph.has(e.morphs.kept[site]!.calls) }
        XCTAssertTrue(Look.all[1].isOn(trying.morph))

        try await a.forget(on: site)
        try await until("the original") { !awake.morph.on && !awake.morph.again && !a.morph.on }
        XCTAssertTrue(trying.morph.on)
        t.show(asleep)
        try await until("it to be back") { asleep.web != nil && asleep.title.contains("Lens") && !asleep.loading }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertFalse(asleep.morph.on)
    }

    /// Back can bring a page back whole, with a morph you've stopped since.
    func testBackDoesNotBringAStoppedMorph() async throws {
        let e = engine()
        let p = try await opened(e, "lens.html")
        _ = await p.add(red, on: site)
        try await p.keep(on: site)
        for replace in [true, false] {
            try await go(p, "tall")
            try await until("the kept morph") { p.morph.on }
            if replace { _ = await p.add(Look(id: "wide", css: "h1 { width: 50px }"), on: site); try await p.keep(on: site) } else { try await p.forget(on: site) }
            p.back()
            try await until("the first page") { p.url?.path() == "/lens.html" && !p.loading }
            try await until("what's kept now") { try await self.bg(p) == (replace ? "rgb(9, 0, 0)" : "rgb(255, 255, 255)") && p.morph.calls.count == (replace ? 2 : 0) }
            try await Task.sleep(for: .milliseconds(300))
            XCTAssertEqual(p.morph.on, replace)
        }
    }

    /// The same one, stopped and then tried again, is one you want.
    func testBackLeavesWhatYouAreTryingAgain() async throws {
        let e = engine()
        let p = try await opened(e, "lens.html")
        _ = await p.add(red, on: site)
        try await p.keep(on: site)
        try await p.forget(on: site)
        _ = await p.add(red, on: site)
        try await go(p, "tall")
        p.back()
        try await until("the first page") { p.url?.path() == "/lens.html" && !p.loading }
        try await Task.sleep(for: .milliseconds(500))
        let now = try await bg(p)
        XCTAssertEqual(now, "rgb(9, 0, 0)")
    }

    /// Asleep again before the page could say what's on it.
    func testAMorphSurvivesFallingAsleepWhileWaking() async throws {
        let p = try await opened(engine(), "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        p.sleep()
        for _ in 0..<3 {
            let w = p.web
            XCTAssertNil(w)
            p.wake()
            try await until("the page to arrive") { p.canSleep && p.web?.url != nil && p.web?.isLoading == true }
            p.sleep()
        }
        p.wake()
        try await until("the morph") { p.morph.on && !p.loading }
    }

    /// A footer inside a link can't be hidden; that doesn't stop the rest.
    func testLessClutterSkipsWhatItCannotHide() async throws {
        let p = try await opened(engine(), "lens.html")
        try await js(p, "document.body.insertAdjacentHTML('beforeend', '<a href=\"/x\"><footer id=\"f1\">by me</footer></a><footer id=\"f2\">end</footer>')")
        let why = await p.add(Look.all[3], on: site)
        XCTAssertNil(why)
        let seen = try await value(p, "['f1', 'f2'].map((i) => document.getElementById(i).checkVisibility()).join()") as? String
        XCTAssertEqual(seen, "true,false")
    }

    /// What was meant for one site does nothing on another.
    func testAMorphStaysOnItsSite() async throws {
        let p = try await opened(engine(), "lens.html", host: "other.test")
        let (added, worn) = (await p.add(red, on: site), await p.wear([["css": red.css, "changes": []]], on: site))
        XCTAssertNotNil(added)
        XCTAssertNotNil(worn)
        let now = try await bg(p)
        XCTAssertEqual(now, "rgb(255, 255, 255)")
        XCTAssertFalse(p.morph.on)
    }

    /// A dialog can be read, and text in a list in a list doesn't keep growing.
    func testTheLooksKeepAPageReadable() async throws {
        let p = try await opened(engine(), "lens.html")
        // iOS enlarges text itself on pages that aren't made for phones.
        try await js(p, "document.documentElement.style.webkitTextSizeAdjust = '100%'; document.body.insertAdjacentHTML('beforeend', '<div role=\"dialog\" id=\"d\"><b>Sure?</b></div><ul><li id=\"l1\">a<ul><li id=\"l2\"><p id=\"l3\">b <a>c</a></p></li></ul></li></ul>')")
        _ = await p.add(Look.all[0], on: site)
        let dialog = try await value(p, "getComputedStyle(document.querySelector('#d')).backgroundColor") as? String
        XCTAssertEqual(dialog, "rgb(20, 22, 26)")
        _ = await p.add(Look.all[2], on: site)
        let sizes = try await value(p, "['l1', 'l2', 'l3'].map((i) => getComputedStyle(document.getElementById(i)).fontSize).join()") as? String
        XCTAssertEqual(sizes, "18.4px,18.4px,18.4px")
    }

    /// Nothing that listens to pages may hold on to them.
    func testASleepingPageReallyLeavesMemory() async throws {
        let e = engine()
        let p = try await opened(e, "lens.html")
        _ = await p.add(red, on: site)
        try await until("the mark") { p.morph.on }
        weak let web = p.web
        p.sleep()
        try await until("it to go") { web == nil }
    }
}
