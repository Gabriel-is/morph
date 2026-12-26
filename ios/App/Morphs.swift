// The morphs you keep, one file per site in the same format as on the Mac.
// Rust checks them (crates/lens), and lens.js checks them again on the page.
import Observation
import WebKit

@MainActor @Observable final class Morphs {
    struct Failed: LocalizedError { var why: String; var errorDescription: String? { why } }
    struct Kept { var site: String; var calls: [Any]; var question: String }

    static let world = WKContentWorld.world(name: "morph")
    static let js = (try? ask(["do": "lens_js"]) as? String) ?? ""

    private(set) var kept: [String: Kept] = [:]
    /// Why some files aren't used.
    private(set) var wrong: [String] = []
    @ObservationIgnored private(set) var script = ""
    @ObservationIgnored private let home: URL

    /// What you kept earlier, since the app started: a page that Back brings
    /// back whole can still have it on.
    @ObservationIgnored private var former: [Kept] = []

    init(_ home: URL) { self.home = home }

    func isFormer(_ m: Morphed) -> Bool {
        func same(_ k: Kept) -> Bool { k.site == m.site && m.has(k.calls) }
        return former.contains(where: same) && !kept.values.contains(where: same)
    }

    /// You want it again, if only to try.
    func trying(_ m: Morphed) { former.removeAll { $0.site == m.site && m.has($0.calls) } }

    nonisolated static func ask(_ q: [String: Any]) throws -> Any {
        let q = String(decoding: try JSONSerialization.data(withJSONObject: q), as: UTF8.self)
        guard let p = morph_ask(q) else { throw Failed(why: "Morph's own code failed.") }
        defer { morph_free(p) }
        let a = try JSONSerialization.jsonObject(with: Data(bytes: p, count: strlen(p))) as? [String: Any]
        guard let ok = a?["ok"] else { throw Failed(why: a?["error"] as? String ?? "Morph's own code failed.") }
        return ok
    }

    func load() {
        guard let a = try? Self.ask(["do": "load", "dir": home.path]) as? [String: Any] else { return }
        kept = Dictionary((a["kept"] as? [[String: Any]] ?? []).map(Self.read).map { ($0.site, $0) }, uniquingKeysWith: { a, _ in a })
        wrong = a["wrong"] as? [String] ?? []
        script = a["script"] as? String ?? ""
        for w in wrong { print("morph: a kept morph isn't used: \(w)") }
    }

    /// As it would be kept, with what you agree to. Throws if it can't be.
    static func check(site: String, calls: [Any]) throws -> Kept { read(try ask(["do": "check", "site": site, "calls": calls]) as? [String: Any] ?? [:]) }
    private static func read(_ v: [String: Any]) -> Kept { Kept(site: v["site"] as? String ?? "", calls: v["calls"] as? [Any] ?? [], question: v["question"] as? String ?? "") }

    func keep(site: String, calls: [Any]) throws {
        // Unreadable while the phone is locked, as are files made in it later.
        let dir = home.appending(path: "lenses")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try FileManager.default.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: dir.path)
        _ = try Self.ask(["do": "save", "dir": home.path, "site": site, "calls": calls])
        if let old = kept[site] { former.append(old) }
    }

    func forget(_ site: String) throws {
        _ = try Self.ask(["do": "forget", "dir": home.path, "site": site])
        if let old = kept[site] { former.append(old) }
    }
}

/// What lens.js says about a page.
struct Morphed {
    var site = "", on = false
    /// The original is showing and the morph can come back.
    var again = false
    var calls: [Any] = []
    /// How many of a kept morph's rules there are, and how many found something.
    var total: Int?, matched: Int?

    init() {}
    init(_ v: [String: Any]) {
        (site, on, again, calls) = (v["site"] as? String ?? "", v["on"] as? Bool ?? false, v["again"] as? Bool ?? false, v["calls"] as? [Any] ?? [])
        (total, matched) = (v["total"] as? Int, v["matched"] as? Int)
    }

    func has(_ other: [Any]) -> Bool { (calls as NSArray).isEqual(to: other) }
}

/// A ready-made morph. It's only data, like one an agent makes on the Mac.
struct Look: Identifiable {
    let id: String
    var icon = "", css: String
    var changes: [[String: Any]] = []

    /// What usually lies over the page: it needs a background of its own.
    private static let over = "body :is(header, nav, dialog, menu, [role=dialog], [role=alertdialog], [role=menu], [role=listbox], [role=banner], [aria-modal=true])"
    /// What's inside one of these is part of what it says, and stays.
    private static let control = "a *, button *, label *, summary *, option *, [role=button] *, [role=link] *, [role=tab] *, [role=menuitem] *, [contenteditable] *"
    /// Text inside other text doesn't grow twice.
    private static let text = "p, li, td, dd, blockquote"

    @MainActor static let all = [
        Look(id: "Dark", icon: "moon", css: "html, body, \(over) { background: #14161a !important } body * { background-color: transparent !important; color: #e8e6e3 !important; border-color: #3a3d42 !important } a, a * { color: #8ab4f8 !important } img, video { filter: brightness(.85) }"),
        Look(id: "Paper", icon: "book", css: "html, body, \(over) { background: #f4ecd8 !important } body * { background-color: transparent !important; color: #43382b !important; font-family: Georgia, serif !important; line-height: 1.65 !important } a, a * { color: #8a4b14 !important }"),
        Look(id: "Bigger text", icon: "textformat.size", css: "body :is(\(text)) { font-size: 1.15em !important; line-height: 1.6 !important } body :is(\(text)) :is(\(text)) { font-size: 1em !important }"),
        Look(id: "Less clutter", icon: "rectangle.portrait", css: "main, article { max-width: 100% !important }", changes: ["aside", "footer", "[role=\"complementary\"]", "[role=\"contentinfo\"]"].map { ["do": "hide", "selector": "\($0):not(\(control))"] }),
    ]

    func isOn(_ m: Morphed) -> Bool { m.calls.contains { ($0 as? [String: Any])?["css"] as? String == css } }
}
