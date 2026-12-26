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
    private(set) var bookmarks: [Bookmark] = []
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

    func has(_ url: URL) -> Bool { Self.any(bookmarks) { $0.url == url } }
    private static func any(_ all: [Bookmark], _ ok: (Bookmark) -> Bool) -> Bool { all.contains { ok($0) || any($0.children ?? [], ok) } }

    func add(_ url: URL, _ name: String) throws { try change { $0.append(Bookmark(name: name.isEmpty ? Address.site(url) : name, url: url)) } }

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
            for b in new {
                if let c = b.children {
                    let i = old.firstIndex { $0.children != nil && $0.name == b.name } ?? { old.append(Bookmark(name: b.name, children: [])); return old.count - 1 }()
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
        if opened == nil {
            do {
                try FileManager.default.createDirectory(at: past, withIntermediateDirectories: true)
                // The files made in it take this over.
                try FileManager.default.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: past.path)
                try past.keepOutOfBackups()
                let db = try Database(past.appending(path: "history"))
                try db.run("CREATE TABLE IF NOT EXISTS visits (url TEXT PRIMARY KEY, title TEXT NOT NULL, last REAL NOT NULL, count INTEGER NOT NULL) WITHOUT ROWID")
                try db.run("CREATE INDEX IF NOT EXISTS by_time ON visits (last)")
                try db.run("DELETE FROM visits WHERE last < ?", [Date.now.timeIntervalSince1970 - Self.remembers])
                opened = db
            } catch { print("morph: no history: \(error)") }
        }
        return opened
    }

    private func write(_ go: (Database) throws -> Void) {
        guard let db = database() else { return }
        do { try go(db) } catch { print("morph: history wasn't written: \(error)") }
        turns += 1
    }

    private static func isPage(_ u: URL) -> Bool { ["http", "https"].contains(u.scheme?.lowercased() ?? "") }

    func visited(_ url: URL) {
        guard Self.isPage(url) else { return }
        write { try $0.run("INSERT INTO visits VALUES (?, '', ?, 1) ON CONFLICT (url) DO UPDATE SET last = excluded.last, count = count + 1", [url.absoluteString, Date.now.timeIntervalSince1970]) }
    }

    func named(_ url: URL, _ title: String) {
        guard Self.isPage(url), !title.isEmpty else { return }
        write { try $0.run("UPDATE visits SET title = ? WHERE url = ?", [title, url.absoluteString]) }
    }

    /// The latest first; with words, only pages that have all of them.
    func history(_ words: String = "", limit: Int = 300) -> [Visit] {
        let words = words.split(separator: " ").map { "%" + $0.replacing(/[\\%_]/) { "\\" + $0.output } + "%" }
        let match = words.map { _ in "(title LIKE ? ESCAPE '\\' OR url LIKE ? ESCAPE '\\')" }.joined(separator: " AND ")
        var out: [Visit] = []
        try? database()?.run("SELECT url, title, last, count FROM visits \(words.isEmpty ? "" : "WHERE " + match) ORDER BY last DESC LIMIT \(limit)", words.flatMap { [$0, $0] }) { r in
            if let u = URL(string: r.text(0)) { out.append(Visit(url: u, title: r.text(1), last: Date(timeIntervalSince1970: r.number(2)), count: Int(r.number(3)))) }
        }
        return out
    }

    /// Returns how many pages weren't there yet.
    func add(_ found: [Visit]) throws -> Int {
        guard let db = database() else { throw Morphs.Failed(why: "The history can't be opened right now. Nothing was added.") }
        defer { turns += 1 }
        let now = Date.now.timeIntervalSince1970
        return try db.together {
            let before = try db.count("visits")
            for v in found where Self.isPage(v.url) && v.last.timeIntervalSince1970 > now - Self.remembers {
                try db.run("INSERT INTO visits VALUES (?, ?, ?, ?) ON CONFLICT (url) DO UPDATE SET last = max(last, excluded.last), count = max(count, excluded.count), title = CASE title WHEN '' THEN excluded.title ELSE title END",
                           [v.url.absoluteString, v.title, min(v.last.timeIntervalSince1970, now), v.count])
            }
            return try db.count("visits") - before
        }
    }

    func forget(_ url: URL) { write { try $0.run("DELETE FROM visits WHERE url = ?", [url.absoluteString]) } }
    func forgetAll() { write { try $0.run("DELETE FROM visits"); try $0.run("VACUUM") } }
}

/// A little SQLite.
@MainActor final class Database {
    struct Failed: Error { var why: String }
    struct Row {
        fileprivate let q: OpaquePointer?
        func text(_ i: Int32) -> String { sqlite3_column_text(q, i).map { String(cString: $0) } ?? "" }
        func number(_ i: Int32) -> Double { sqlite3_column_double(q, i) }
    }
    private nonisolated(unsafe) var db: OpaquePointer?
    private nonisolated(unsafe) var ready: [String: OpaquePointer] = [:]

    init(_ file: URL) throws {
        guard sqlite3_open(file.path, &db) == SQLITE_OK else { throw Failed(why: "can't open") }
        // What's deleted is overwritten, not just marked as free.
        try run("PRAGMA secure_delete = ON")
    }

    deinit {
        for q in ready.values { sqlite3_finalize(q) }
        sqlite3_close(db)
    }

    func run(_ sql: String, _ values: [Any] = [], each: (Row) -> Void = { _ in }) throws {
        var q = ready[sql]
        if q == nil {
            guard sqlite3_prepare_v2(db, sql, -1, &q, nil) == SQLITE_OK else { throw Failed(why: String(cString: sqlite3_errmsg(db))) }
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
            default: throw Failed(why: String(cString: sqlite3_errmsg(db)))
            }
        }
    }

    func count(_ table: String) throws -> Int {
        var n = 0
        try run("SELECT count(*) FROM \(table)") { n = Int($0.number(0)) }
        return n
    }

    /// All of it or nothing.
    func together<T>(_ go: () throws -> T) throws -> T {
        try run("BEGIN")
        do { let r = try go(); try run("COMMIT"); return r } catch { try? run("ROLLBACK"); throw error }
    }
}
