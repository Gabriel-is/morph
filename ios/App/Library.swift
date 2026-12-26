// Bookmarks, and the pages you've been to. Both stay on this phone.
import Observation
import SQLite3
import WebKit

struct Bookmark: Codable, Identifiable, Sendable {
    var id = UUID()
    var name: String
    /// A folder has children instead.
    var url: URL?
    var children: [Bookmark]?
}

struct Visit: Identifiable, Sendable {
    var url: URL, title: String, last: Date, count = 1
    var id: URL { url }
}

/// What a file from another browser held.
struct Found: Sendable {
    var bookmarks: [Bookmark], history: [Visit], skipped: Int

    /// Reading and checking is Rust's work (crates/phone/src/import.rs). Not on
    /// the main thread: a file can be big.
    static func read(_ file: URL) async throws -> Found {
        try await Task.detached {
            let open = file.startAccessingSecurityScopedResource()
            defer { if open { file.stopAccessingSecurityScopedResource() } }
            let a = try Morphs.ask(["do": "import", "file": file.path]) as? [String: Any] ?? [:]
            func node(_ v: [String: Any]) -> Bookmark? {
                let name = v["name"] as? String ?? ""
                if let c = v["children"] as? [[String: Any]] { return Bookmark(name: name, children: c.compactMap(node)) }
                return (v["url"] as? String).flatMap { URL(string: $0) }.map { Bookmark(name: name, url: $0) }
            }
            let history = (a["history"] as? [[String: Any]] ?? []).compactMap { v in
                (v["url"] as? String).flatMap { URL(string: $0) }.map { Visit(url: $0, title: v["title"] as? String ?? "", last: Date(timeIntervalSince1970: v["last"] as? Double ?? 0), count: v["count"] as? Int ?? 1) }
            }
            return Found(bookmarks: (a["bookmarks"] as? [[String: Any]] ?? []).compactMap(node), history: history, skipped: a["skipped"] as? Int ?? 0)
        }.value
    }
}

@MainActor @Observable final class Library {
    private(set) var bookmarks: [Bookmark] = [] { didSet { saved = Self.urls(bookmarks) } }
    /// The bar asks while you scroll.
    private var saved: Set<URL> = []
    /// Goes up when the history changes.
    private(set) var turns = 0
    @ObservationIgnored private let marks: KeptFile
    @ObservationIgnored private let past: URL
    @ObservationIgnored private var opened: Database?
    /// As long as Chromium, and so Morph on the Mac, remembers.
    static let remembers: TimeInterval = 90 * 24 * 3600

    /// `past` is a folder of its own: it never goes into a backup.
    init(bookmarks: URL, past: URL) { (marks, self.past) = (KeptFile(bookmarks), past) }

    // ---- Bookmarks ----

    func load() {
        marks.read { bookmarks = try JSONDecoder().decode([Bookmark].self, from: $0) }
    }

    private func change(_ go: (inout [Bookmark]) -> Void) throws {
        load()
        guard marks.settled else { throw Morphs.Failed(why: "Your bookmarks can't be read right now. Nothing was changed.") }
        var new = bookmarks
        go(&new)
        try marks.write(JSONEncoder().encode(new))
        bookmarks = new
    }

    func has(_ url: URL) -> Bool { saved.contains(url) }
    private static func urls(_ all: [Bookmark]) -> Set<URL> { all.reduce(into: []) { s, b in if let u = b.url { s.insert(u) }; if let c = b.children { s.formUnion(urls(c)) } } }

    func add(_ url: URL, _ name: String) throws { try change { $0.append(Bookmark(name: name.isEmpty ? Address.site(url) : name, url: url)) } }

    func toggle(_ url: URL, _ name: String) {
        do { if has(url) { try remove { $0.url == url } } else { try add(url, name) } } catch { said = error.localizedDescription }
    }

    func remove(where bad: (Bookmark) -> Bool) throws {
        func without(_ all: [Bookmark]) -> [Bookmark] { all.filter { !bad($0) }.map { var b = $0; b.children = b.children.map(without); return b } }
        try change { $0 = without($0) }
    }

    /// Adds what isn't there yet, folder by folder, so importing twice adds
    /// nothing. Returns how many.
    func add(_ found: [Bookmark]) throws -> Int {
        var n = 0
        func merge(_ new: [Bookmark], into old: inout [Bookmark]) {
            var urls = Set(old.compactMap(\.url))
            var folders = Dictionary(old.indices.filter { old[$0].children != nil }.map { (old[$0].name, $0) }, uniquingKeysWith: { a, _ in a })
            for b in new {
                if let c = b.children {
                    let i = folders[b.name] ?? { old.append(Bookmark(name: b.name, children: [])); return old.count - 1 }()
                    folders[b.name] = i
                    merge(c, into: &old[i].children!)
                } else if let u = b.url, urls.insert(u).inserted { old.append(b); n += 1 }
            }
        }
        try change { merge(found, into: &$0) }
        return n
    }

    // ---- History ----

    /// Nil while the phone is locked.
    private func database() -> Database? {
        // One that's damaged is replaced, once.
        for _ in 0..<2 where opened == nil {
            do {
                try FileManager.default.createDirectory(at: past, withIntermediateDirectories: true)
                // The files made in it take this over.
                try FileManager.default.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: past.path)
                try past.keepOutOfBackups()
                let db = try Database(past.appending(path: Self.file))
                try db.run("CREATE TABLE IF NOT EXISTS visits (url TEXT PRIMARY KEY, title TEXT NOT NULL, last REAL NOT NULL, count INTEGER NOT NULL) WITHOUT ROWID")
                try db.run("CREATE INDEX IF NOT EXISTS by_time ON visits (last)")
                swept = .distantPast
                opened = db
            } catch {
                print("morph: no history: \(error)")
                if !startAgain(error) { break }
            }
        }
        return opened
    }
    private static let file = "history"

    /// Only a file SQLite can't make sense of, never one that's just locked.
    /// It isn't kept: nobody could open it, and it has pages you may have
    /// removed since.
    private func startAgain(_ e: Error) -> Bool {
        guard (e as? Database.Failed)?.damaged == true else { return false }
        opened = nil
        try? FileManager.default.removeItem(at: past.appending(path: Self.file + "-journal"))
        return (try? FileManager.default.removeItem(at: past.appending(path: Self.file))) != nil
    }

    @discardableResult private func write(_ go: (Database) throws -> Void) -> Bool {
        guard let db = database() else { return false }
        defer { turns += 1 }
        do { try go(db); return true } catch {
            print("morph: history wasn't written: \(error)")
            return startAgain(error)
        }
    }

    /// A page can give itself an address of megabytes; the import has the same limit.
    static func isPage(_ u: URL) -> Bool { ["http", "https"].contains(u.scheme?.lowercased() ?? "") && u.absoluteString.utf8.count < 20_000 }

    /// When pages from too long ago were last deleted, and how many have come since.
    @ObservationIgnored var swept = Date.distantPast
    @ObservationIgnored private var since = 0
    /// A page left open can go on giving itself new addresses.
    static let most = 100_000, longest = 2000

    func visited(_ url: URL) {
        guard Self.isPage(url), url.absoluteString.utf8.count <= Self.longest else { return }
        since += 1
        write {
            try $0.run("INSERT INTO visits VALUES (?, '', ?, 1) ON CONFLICT (url) DO UPDATE SET last = excluded.last, count = count + 1", [url.absoluteString, Date.now.timeIntervalSince1970])
            guard abs(swept.timeIntervalSinceNow) > 86_400 || since >= 1000 else { return }
            try $0.run("DELETE FROM visits WHERE last < ?", [Date.now.timeIntervalSince1970 - Self.remembers])
            try $0.run("DELETE FROM visits WHERE last < (SELECT last FROM visits ORDER BY last DESC LIMIT 1 OFFSET \(Self.most))")
            (swept, since) = (.now, 0)
        }
    }

    func named(_ url: URL, _ title: String) {
        guard Self.isPage(url), !title.isEmpty else { return }
        write { try $0.run("UPDATE visits SET title = ?1 WHERE url = ?2 AND title != ?1", [title, url.absoluteString]) }
    }

    /// The latest first; with words, only pages that have all of them.
    func history(_ words: String = "", limit: Int = 300) -> [Visit] {
        // LIKE only knows that "A" is "a". Addresses have other letters encoded.
        let words = words.split(separator: " ").map(String.init)
        let match = words.map { ($0.utf8.allSatisfy { $0 < 128 } ? "(title LIKE ? ESCAPE '\\'" : "(holds(title, ?)") + " OR url LIKE ? ESCAPE '\\') AND " }.joined()
        func like(_ s: String) -> String { "%" + s.replacing(/[\\%_]/) { "\\" + $0.output } + "%" }
        let values = words.flatMap { w in
            w.utf8.allSatisfy { $0 < 128 } ? [like(w), like(w)] : [w, like(w.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? w)]
        }
        var out: [Visit] = []
        do {
            try database()?.run("SELECT url, title, last, count FROM visits WHERE \(match) last > ? ORDER BY last DESC LIMIT \(limit)", values + [Date.now.timeIntervalSince1970 - Self.remembers]) { r in
                if let u = URL(string: r.text(0)) { out.append(Visit(url: u, title: r.text(1), last: Date(timeIntervalSince1970: r.number(2)), count: r.whole(3))) }
            }
        } catch { _ = startAgain(error) }
        return out
    }

    /// Returns how many pages weren't there yet. A bit at a time, so the app
    /// stays quick; adding the same again is harmless.
    /// `since`: how often you had cleared the history when it began.
    func add(_ found: [Visit], since: Int? = nil) async throws -> Int {
        guard !found.isEmpty else { return 0 }
        var n = 0
        let was = since ?? cleared
        func go() throws { if cleared != was { throw Morphs.Failed(why: "You cleared the history meanwhile, so it wasn't added.") } }
        for i in stride(from: 0, to: found.count, by: 1000) {
            try go()
            n += try add(found[i..<min(i + 1000, found.count)])
            await Task.yield()
        }
        try go()
        return n
    }

    private func add(_ some: ArraySlice<Visit>) throws -> Int {
        guard let db = database() else { throw Morphs.Failed(why: "The history can't be opened right now.") }
        defer { turns += 1 }
        let now = Date.now.timeIntervalSince1970
        return try db.together {
            let before = try db.count("visits")
            for v in some where Self.isPage(v.url) && v.last.timeIntervalSince1970 > now - Self.remembers {
                try db.run("INSERT INTO visits VALUES (?, ?, ?, ?) ON CONFLICT (url) DO UPDATE SET last = max(last, excluded.last), count = max(count, excluded.count), title = CASE title WHEN '' THEN excluded.title ELSE title END",
                           [v.url.absoluteString, v.title, min(v.last.timeIntervalSince1970, now), v.count])
            }
            return try db.count("visits") - before
        }
    }

    func forget(_ url: URL) { if !write({ try $0.run("DELETE FROM visits WHERE url = ?", [url.absoluteString]) }) { said = Self.kept } }
    func forgetAll() {
        if write({ try $0.run("DELETE FROM visits"); try $0.run("VACUUM") }) { cleared += 1 } else { said = Self.kept }
    }
    private static let kept = "Your history can't be changed right now. It may still be there."
    /// How often. An import that began before the last time adds no pages.
    @ObservationIgnored private(set) var cleared = 0

    // ---- Bringing them over ----

    /// Here and not in the screen, so closing that loses nothing.
    private(set) var bringing = false
    /// What came of it, until you've seen it.
    var said: String?

    func bringOver(_ file: URL) {
        guard !bringing else { return }
        bringing = true
        let was = cleared
        Task {
            // What you haven't seen yet stays.
            let result = await bring(file, since: was)
            said = said.map { $0 + "\n\n" + result } ?? result
            bringing = false
        }
    }
}

/// A little SQLite.
@MainActor final class Database {
    struct Failed: Error { var why: String, damaged = false }
    private func failed() -> Failed { Failed(why: String(cString: sqlite3_errmsg(db)), damaged: [SQLITE_NOTADB, SQLITE_CORRUPT].contains(sqlite3_errcode(db) & 0xff)) }
    struct Row {
        fileprivate let q: OpaquePointer?
        func text(_ i: Int32) -> String { sqlite3_column_text(q, i).map { String(cString: $0) } ?? "" }
        func number(_ i: Int32) -> Double { sqlite3_column_double(q, i) }
        func whole(_ i: Int32) -> Int { Int(sqlite3_column_int64(q, i)) }
    }
    private nonisolated(unsafe) var db: OpaquePointer?
    private nonisolated(unsafe) var ready: [String: OpaquePointer] = [:]

    init(_ file: URL) throws {
        guard sqlite3_open(file.path, &db) == SQLITE_OK else { throw Failed(why: "can't open") }
        // What's deleted is overwritten, not just marked as free.
        try run("PRAGMA secure_delete = ON")
        // Whether a text has a word in it, in any alphabet.
        sqlite3_create_function(db, "holds", 2, SQLITE_UTF8 | SQLITE_DETERMINISTIC, nil, { c, _, v in
            guard let v, let text = sqlite3_value_text(v[0]), let word = sqlite3_value_text(v[1]) else { return }
            let found = String(cString: text).range(of: String(cString: word), options: [.caseInsensitive, .diacriticInsensitive]) != nil
            sqlite3_result_int(c, found ? 1 : 0)
        }, nil, nil)
    }

    deinit {
        for q in ready.values { sqlite3_finalize(q) }
        sqlite3_close(db)
    }

    func run(_ sql: String, _ values: [Any] = [], each: (Row) -> Void = { _ in }) throws {
        var q = ready[sql]
        if q == nil {
            guard sqlite3_prepare_v2(db, sql, -1, &q, nil) == SQLITE_OK else { throw failed() }
            ready[sql] = q
        }
        defer { sqlite3_reset(q); sqlite3_clear_bindings(q) }
        for (i, v) in values.enumerated() {
            let i = Int32(i + 1)
            switch v {
            case let v as String: sqlite3_bind_text(q, i, v, -1, unsafeBitCast(-1, to: sqlite3_destructor_type.self)) // SQLite makes its own copy
            case let v as Int: sqlite3_bind_int64(q, i, Int64(v))
            case let v as Double: sqlite3_bind_double(q, i, v)
            default: throw Failed(why: "can't store \(type(of: v))")
            }
        }
        while true {
            switch sqlite3_step(q) {
            case SQLITE_ROW: each(Row(q: q))
            case SQLITE_DONE: return
            default: throw failed()
            }
        }
    }

    func count(_ table: String) throws -> Int {
        var n = 0
        try run("SELECT count(*) FROM \(table)") { n = $0.whole(0) }
        return n
    }

    /// All of it or nothing.
    func together<T>(_ go: () throws -> T) throws -> T {
        try run("BEGIN")
        do { let r = try go(); try run("COMMIT"); return r } catch { try? run("ROLLBACK"); throw error }
    }
}
