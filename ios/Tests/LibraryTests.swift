// Bookmarks and history, and bringing them over from another browser.
import WebKit
import XCTest
@testable import Morph

@MainActor final class LibraryTests: PhoneTests {
    func library(_ dir: URL? = nil) -> Library {
        let dir = dir ?? folder()
        return Library(bookmarks: dir.appending(path: "Morph/bookmarks.json"), past: dir.appending(path: "History"))
    }
    func url(_ s: String) -> URL { URL(string: s)! }

    func testPagesYouVisitAreRemembered() async throws {
        let e = engine()
        let t = Tabs { TestPage(e) }
        addTeardownBlock { @MainActor in for p in t.all { p.end() } }
        t.awake = 1
        let p = t.current
        for n in ["A", "B"] {
            p.go("https://\(site)/page?t=\(n)")
            try await until(n) { p.title == n && !p.loading }
        }
        try await js(p, "history.pushState(null, '', '/inside')")
        try await until("its own address") { p.url?.path() == "/inside" }
        p.go("https://slow.test/never")
        try await until("the request") { try await arrived().contains { $0.host == "slow.test" } }
        p.stop()
        let all = e.library.history()
        XCTAssertEqual(all.map(\.url.absoluteString), ["/inside", "/page?t=B", "/page?t=A"].map { "https://\(site)\($0)" }, "what never arrived isn't there")
        try await until("their names") { e.library.history().map(\.title) == ["B", "B", "A"] }
        // Waking a tab isn't a visit.
        let was = all[0].last
        t.open()
        t.show(p)
        try await until("it to be back") { p.web != nil && !p.loading && p.web?.url != nil }
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(e.library.history().first?.last, was)
    }

    /// A site that changes its address and title without loading.
    func testEachAddressKeepsItsOwnName() async throws {
        let e = engine(), p = page(e)
        p.go("https://\(site)/page?t=First")
        try await until("its name") { e.library.history().first?.title == "First" }
        for (n, script) in ["history.pushState(null, '', '/1'); document.title = 'One'", "history.pushState(null, '', '/2'); setTimeout(() => document.title = 'Two', 100)", "document.title = 'Three'; history.pushState(null, '', '/3')"].enumerated() {
            try await js(p, script)
            try await until("page \(n + 1)") { e.library.history().first?.title == ["One", "Two", "Three"][n] }
            try await Task.sleep(for: .milliseconds(400))
        }
        XCTAssertEqual(e.library.history().map(\.title), ["Three", "Two", "One", "First"])
        // One that never stops changing its name.
        try await js(p, "let n = 0; setInterval(() => document.title = 'x'.repeat(5000) + n++, 1)")
        let was = e.library.turns
        try await Task.sleep(for: .seconds(1))
        XCTAssertLessThan(e.library.turns - was, 6)
        XCTAssertLessThanOrEqual(e.library.history().first?.title.count ?? 0, 300)
    }

    /// An element named "title" hides the page's own title from scripts.
    func testAPageCannotHideItsAddress() async throws {
        let e = engine(), p = page(e)
        p.go("https://\(site)/page?t=First")
        try await until("the page") { p.title == "First" && !p.loading }
        try await js(p, "document.body.insertAdjacentHTML('beforeend', '<form name=title></form><img name=title>'); history.pushState(null, '', '/moved')")
        try await until("its new address") { p.url?.path() == "/moved" }
        XCTAssertEqual(e.library.history().first?.url.path(), "/moved")
    }

    func testAnEndlessAddressIsNotRemembered() async throws {
        let e = engine(), p = page(e)
        p.go("https://\(site)/page?t=First")
        try await until("the page") { p.title == "First" && !p.loading }
        try await js(p, "history.pushState(null, '', '/' + 'x'.repeat(1000000))")
        try await until("it") { (p.url?.path().count ?? 0) > 1000 }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(e.library.history().count, 1)
        XCTAssertEqual(e.library.history().first?.title, "First")
    }

    /// While the next page loads, the bar has its address and not yet its name.
    func testABookmarkHasTheRightName() async throws {
        let e = engine(), p = page(e), l = e.library
        p.go("https://\(site)/page?t=First")
        try await until("the page") { p.title == "First" && !p.loading }
        l.toggle(p.url!, p.name(of: p.url!))
        p.go("https://slow.test/never")
        l.toggle(p.url!, p.name(of: p.url!))
        p.stop()
        XCTAssertEqual(l.bookmarks.map(\.name), ["First", "slow.test"])
        l.toggle(url("https://slow.test/never"), "")
        XCTAssertEqual(l.bookmarks.count, 1)
        XCTAssertNil(l.said)
    }

    func testABookmarkThatFailsSaysSo() throws {
        let dir = folder(), f = dir.appending(path: "Morph/bookmarks.json")
        try library(dir).add(url("https://a.test/"), "A")
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path)
        let l = library(dir)
        l.toggle(url("https://b.test/"), "B")
        XCTAssertNotNil(l.said)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
        l.load()
        XCTAssertEqual(l.bookmarks.map(\.name), ["A"])
    }

    /// Also in an app that's never closed.
    func testOldPagesAreDeleted() throws {
        let dir = folder(), l = library(dir)
        l.visited(url("https://new.test/"))
        let db = try Database(dir.appending(path: "History/history"))
        try db.run("INSERT INTO visits VALUES ('https://old.test/', '', ?, 1)", [Date.now.timeIntervalSince1970 - 91 * 86_400])
        l.visited(url("https://new.test/"))
        XCTAssertEqual(try db.count("visits"), 2, "once a day is enough")
        l.swept = .now - 90_000
        l.visited(url("https://new.test/"))
        XCTAssertEqual(try db.count("visits"), 1)
    }

    /// However many addresses a page gives itself.
    func testHistoryHasALimit() throws {
        let dir = folder(), l = library(dir)
        l.visited(url("https://a.test/"))
        let db = try Database(dir.appending(path: "History/history"))
        try db.run("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100500) INSERT INTO visits SELECT 'https://spam.test/' || i, '', ? + i / 1000.0, 1 FROM n", [Date.now.timeIntervalSince1970 - 1000])
        for n in 0..<1000 { l.visited(url("https://b.test/\(n)")) }
        XCTAssertLessThanOrEqual(try db.count("visits"), Library.most + 1)
        XCTAssertEqual(l.history("b.test", limit: 2000).count, 1000, "the newest stay")
        l.visited(url("https://long.test/" + String(repeating: "x", count: 2000)))
        XCTAssertEqual(l.history("long.test").count, 0)
    }

    func testClearingStopsAnImport() async throws {
        let l = library()
        let adding = Task { try await l.add((0..<20_000).map { Visit(url: url("https://a.test/\($0)"), title: "", last: .now) }) }
        try await until("some of them") { !l.history().isEmpty }
        l.forgetAll()
        do { _ = try await adding.value; XCTFail("it went on") } catch {}
        XCTAssertEqual(l.history().count, 0)
    }

    /// Also one that's still reading its file.
    func testClearingStopsAnImportThatIsStillReading() async throws {
        let l = library(), dir = folder(), file = dir.appending(path: "h.json")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(#"{"metadata":{"data_type":"history"},"history":[{"url":"https://a.test/","time_usec":\#(Int(Date.now.timeIntervalSince1970 * 1e6))}]}"#.utf8).write(to: file)
        l.bringOver(file)
        l.forgetAll()
        try await until("the import to end") { !l.bringing }
        XCTAssertEqual(l.history().count, 0)
        XCTAssertEqual(l.said, "You cleared the history meanwhile, so it wasn't added.")
        // What went wrong before isn't lost, and the next import works.
        l.bringOver(file)
        try await until("the second") { !l.bringing }
        XCTAssertEqual(l.history().count, 1)
        XCTAssertTrue(l.said!.contains("meanwhile") && l.said!.contains("Added 0 bookmarks and 1 page"), l.said!)
    }

    func testClearingThatFailsSaysSo() throws {
        let dir = folder(), f = dir.appending(path: "History/history")
        library(dir).visited(url("https://a.test/"))
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path)
        let l = library(dir)
        l.forgetAll()
        XCTAssertNotNil(l.said)
        l.said = nil
        l.forget(url("https://a.test/"))
        XCTAssertNotNil(l.said)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
        l.said = nil
        l.forgetAll()
        XCTAssertNil(l.said)
        XCTAssertEqual(l.history().count, 0)
    }

    func testAnImportSaysWhatItLeftOut() async throws {
        let l = library(), dir = folder(), file = dir.appending(path: "h.json")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(#"{"metadata":{"data_type":"history"},"history":[{"url":"https://old.test/","time_usec":1000000}]}"#.utf8).write(to: file)
        let said = await l.bring(file)
        XCTAssertTrue(said.hasPrefix("Nothing was added. Left out 1 page from more than 90 days"), said)
    }

    func testOtherAlphabets() {
        let l = library()
        l.visited(url("https://a.test/")); l.named(url("https://a.test/"), "Мій Київ")
        l.visited(url("https://uk.test/%D0%9A%D0%B8%D1%97%D0%B2"))
        l.visited(url("https://b.test/")); l.named(url("https://b.test/"), "Café")
        XCTAssertEqual(l.history("київ").map(\.url.host), ["a.test"])
        XCTAssertEqual(Set(l.history("Київ").map(\.url.host)), ["a.test", "uk.test"])
        XCTAssertEqual(l.history("мій київ").count, 1)
        XCTAssertEqual(l.history("CAFÉ").count, 1)
    }

    /// A damaged file is replaced, and history goes on.
    func testDamagedHistoryStartsAgain() throws {
        let dir = folder(), f = dir.appending(path: "History/history"), a = url("https://a.test/")
        try FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(repeating: 7, count: 9000).write(to: f)
        let l = library(dir)
        l.visited(a)
        XCTAssertEqual(l.history().count, 1)
        // One that just can't be opened now is left alone.
        l.visited(a)
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path)
        let locked = library(dir)
        locked.visited(a)
        XCTAssertEqual(locked.history().count, 0)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
        XCTAssertEqual(locked.history().count, 1)
    }

    func testSearchingAndForgetting() throws {
        let dir = folder(), l = library(dir)
        for u in ["https://a.test/100%25_cats", "https://b.test/dogs", "about:blank", "file:///etc/passwd"] { l.visited(url(u)) }
        l.named(url("https://b.test/dogs"), "Dogs & Cats")
        XCTAssertEqual(l.history("cats").count, 2)
        XCTAssertEqual(l.history("dogs CATS").map(\.url.host), ["b.test"])
        XCTAssertEqual(l.history("%").count, 1, "signs mean themselves")
        XCTAssertEqual(l.history("' OR 1=1 --").count, 0)
        l.forget(url("https://b.test/dogs"))
        XCTAssertEqual(library(dir).history().map(\.url.host), ["a.test"])
        l.forgetAll()
        XCTAssertEqual(l.history().count, 0)
        for f in try FileManager.default.contentsOfDirectory(at: dir.appending(path: "History"), includingPropertiesForKeys: nil) {
            XCTAssertNil(try Data(contentsOf: f).range(of: Data("cats".utf8)), "nothing is left in \(f.lastPathComponent)")
        }
        XCTAssertEqual(try dir.appending(path: "History").resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
    }

    func testBookmarks() throws {
        let dir = folder(), l = library(dir)
        try l.add(url("https://a.test/"), "A")
        XCTAssertTrue(l.has(url("https://a.test/")))
        let more = [Bookmark(name: "F", children: [Bookmark(name: "B", url: url("https://b.test/")), Bookmark(name: "G", children: [Bookmark(name: "C", url: url("https://c.test/"))])]), Bookmark(name: "A again", url: url("https://a.test/"))]
        XCTAssertEqual(try l.add(more), 2)
        XCTAssertEqual(try l.add(more), 0, "twice adds nothing")
        let later = library(dir)
        later.load()
        XCTAssertEqual(later.bookmarks.map(\.name), ["A", "F"])
        XCTAssertTrue(later.has(url("https://c.test/")))
        try later.remove { $0.url == url("https://c.test/") }
        XCTAssertFalse(later.has(url("https://c.test/")))
    }

    func testBookmarksThatCannotBeReadAreNotReplaced() throws {
        let dir = folder(), f = dir.appending(path: "Morph/bookmarks.json")
        try library(dir).add(url("https://a.test/"), "A")
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path)
        let l = library(dir)
        XCTAssertThrowsError(try l.add(url("https://b.test/"), "B"))
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
        try l.add(url("https://b.test/"), "B")
        XCTAssertEqual(l.bookmarks.map(\.name), ["A", "B"])
    }

    func testBringingAFileOver() async throws {
        let dir = folder(), l = library(dir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let now = Int(Date.now.timeIntervalSince1970 * 1e6)
        let file = dir.appending(path: "History.json")
        try Data(#"{"metadata":{"data_type":"history"},"history":[{"url":"https://a.test/","title":"A","time_usec":\#(now),"visits_count":2},{"url":"https://old.test/","time_usec":1,"visits_count":1}]}"#.utf8).write(to: file)
        let first = await l.bring(file)
        XCTAssertEqual(first, "Added 0 bookmarks and 1 page of history. Left out 1 page from more than 90 days ago: Morph doesn't keep those.")
        let again = await l.bring(file)
        XCTAssertEqual(again, "Nothing was added. Left out 1 page from more than 90 days ago: Morph doesn't keep those.")
        let page = dir.appending(path: "b.html")
        try Data("<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://b.test/\">B</A><DT><A HREF=\"javascript:1\">S</A></DL>".utf8).write(to: page)
        let marks = await l.bring(page)
        XCTAssertEqual(marks, "Added 1 bookmark and 0 pages of history. Left out 1 bookmark that isn't a web page.")
        // A count that's too big, and history that can't be opened.
        try Data(#"{"metadata":{"data_type":"history"},"history":[{"url":"https://big.test/","time_usec":\#(now),"visits_count":9223372036854775807}]}"#.utf8).write(to: file)
        _ = await l.bring(file)
        XCTAssertEqual(l.history("big").first?.count, 1_000_000)
        let zip = dir.appending(path: "broken.zip")
        try Data("PK".utf8).write(to: zip)
        l.bringOver(zip)
        XCTAssertTrue(l.bringing)
        try await until("an answer") { l.said != nil }
        XCTAssertTrue(l.said!.contains("damaged") && l.said!.contains("Delete the file now"), l.said!)
        let bad = await l.bring(dir.appending(path: "Morph"))
        XCTAssertFalse(bad.hasPrefix("Added"), bad)
    }

    func testALongHistoryIsQuick() async throws {
        let l = library()
        let began = ContinuousClock.now
        let new = try await l.add((0..<50_000).map { Visit(url: url("https://s\($0 % 900).test/page/\($0)"), title: "Page number \($0)", last: .now - Double($0)) })
        XCTAssertEqual(new, 50_000)
        let added = ContinuousClock.now
        XCTAssertEqual(l.history("number 49999").count, 1)
        let found = ContinuousClock.now
        l.visited(url("https://new.test/"))
        print("measured: 50,000 pages: added in \((added - began) / .milliseconds(1)) ms, searched in \((found - added) / .milliseconds(1)) ms, one visit \((ContinuousClock.now - found) / .milliseconds(1)) ms")
        XCTAssertLessThan(found - added, .milliseconds(300))
    }
}
