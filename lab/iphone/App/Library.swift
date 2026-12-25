// Bookmarks and history that Morph on the Mac brought over from Chrome: the
// same two files, `Bookmarks` (JSON) and `History` (SQLite), read as they are.
import Foundation
import SQLite3

struct Bookmark: Identifiable, Hashable {
    let id = UUID()
    var name: String
    var url: URL?
    var children: [Bookmark]?
}

struct Visited: Identifiable, Hashable {
    let id = UUID()
    var title: String
    var url: URL
    var last: Date
}

enum Library {
    static func bookmarks(_ file: URL) throws -> [Bookmark] {
        guard let o = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any], let roots = o["roots"] as? [String: Any] else { throw CocoaError(.fileReadCorruptFile) }
        return ["bookmark_bar", "other", "synced"].compactMap { (roots[$0] as? [String: Any]).flatMap(node) }.filter { $0.children?.isEmpty == false }
    }

    private static func node(_ n: [String: Any]) -> Bookmark? {
        let name = n["name"] as? String ?? ""
        if let c = n["children"] as? [[String: Any]] { return Bookmark(name: name, url: nil, children: c.compactMap(node)) }
        // Web pages only: tapping anything else could open or run something.
        guard let s = n["url"] as? String, let u = URL(string: s), ["http", "https"].contains(u.scheme) else { return nil }
        return Bookmark(name: name, url: u)
    }

    static func history(_ file: URL, limit: Int32 = 500) throws -> [Visited] {
        var db: OpaquePointer?, q: OpaquePointer?
        defer { sqlite3_finalize(q); sqlite3_close(db) }
        guard sqlite3_open_v2(file.path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK,
              sqlite3_prepare_v2(db, "SELECT url, title, last_visit_time FROM urls WHERE hidden = 0 AND (url LIKE 'http://%' OR url LIKE 'https://%') ORDER BY last_visit_time DESC LIMIT ?", -1, &q, nil) == SQLITE_OK else { throw CocoaError(.fileReadCorruptFile) }
        sqlite3_bind_int(q, 1, limit)
        var out: [Visited] = []
        while sqlite3_step(q) == SQLITE_ROW {
            guard let u = sqlite3_column_text(q, 0), let url = URL(string: String(cString: u)) else { continue }
            let title = sqlite3_column_text(q, 1).map { String(cString: $0) } ?? ""
            // Chromium counts microseconds from 1601.
            out.append(Visited(title: title, url: url, last: Date(timeIntervalSince1970: Double(sqlite3_column_int64(q, 2)) / 1e6 - 11_644_473_600)))
        }
        return out
    }
}
