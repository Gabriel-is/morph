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
        XCTAssertEqual(all.map(\.title).dropFirst(), ["B", "A"])
        // Waking a tab isn't a visit.
        let was = all[0].last
        t.open()
        t.show(p)
        try await until("it to be back") { p.web != nil && !p.loading && p.web?.url != nil }
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(e.library.history().first?.last, was)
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
        XCTAssertEqual(first, "Added 0 bookmarks and 1 page of history.")
        let again = await l.bring(file)
        XCTAssertEqual(again, "Nothing new: it's all here already.")
        let page = dir.appending(path: "b.html")
        try Data("<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://b.test/\">B</A><DT><A HREF=\"javascript:1\">S</A></DL>".utf8).write(to: page)
        let marks = await l.bring(page)
        XCTAssertEqual(marks, "Added 1 bookmark and 0 pages of history. Left out 1 bookmark that isn't a web page.")
        let bad = await l.bring(dir.appending(path: "Morph"))
        XCTAssertFalse(bad.hasPrefix("Added"), bad)
    }

    func testALongHistoryIsQuick() throws {
        let l = library()
        let began = ContinuousClock.now
        XCTAssertEqual(try l.add((0..<50_000).map { Visit(url: url("https://s\($0 % 900).test/page/\($0)"), title: "Page number \($0)", last: .now - Double($0)) }), 50_000)
        let added = ContinuousClock.now
        XCTAssertEqual(l.history("number 49999").count, 1)
        let found = ContinuousClock.now
        l.visited(url("https://new.test/"))
        print("measured: 50,000 pages: added in \((added - began) / .milliseconds(1)) ms, searched in \((found - added) / .milliseconds(1)) ms, one visit \((ContinuousClock.now - found) / .milliseconds(1)) ms")
        XCTAssertLessThan(found - added, .milliseconds(300))
    }
}
