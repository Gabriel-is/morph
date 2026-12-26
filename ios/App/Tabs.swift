// The open tabs: which one is on screen, which are awake, and the file that
// brings them back.
import Observation
import WebKit

@MainActor @Observable final class Tabs {
    /// Never empty: closing the last one leaves a blank one.
    private(set) var all: [Page] = []
    private(set) var current: Page
    /// Pages kept in memory at once; those seen longest ago go to sleep first.
    @ObservationIgnored var awake = 4
    /// Typing an address: a page can't come in between with a window.
    @ObservationIgnored var typing = false
    @ObservationIgnored private var recent: [UUID]
    @ObservationIgnored private let make: () -> Page
    @ObservationIgnored private let file: URL?
    /// Off while last time's tabs are still to be read, so they aren't lost.
    @ObservationIgnored private var restored = false
    @ObservationIgnored private var saving = false

    /// `make` gives a blank page. Without a file nothing is kept.
    init(file: URL? = nil, make: @escaping () -> Page = { Page(.shared) }) {
        (self.file, self.make) = (file, make)
        let first = make()
        (current, all, recent) = (first, [first], [first.id])
        first.tabs = self
    }

    private func add(after p: Page? = nil) -> Page {
        let new = make()
        new.tabs = self
        all.insert(new, at: p.flatMap { p in all.firstIndex { $0 === p } }.map { $0 + 1 } ?? all.count)
        return new
    }

    /// A new tab on screen; blank without an address. A blank one that's
    /// already there will do.
    @discardableResult func open(_ url: URL? = nil) -> Page {
        let p = all.first { $0.url == nil } ?? add()
        if let url { p.open(url) }
        show(p)
        return p
    }

    /// A window a page opened. Nil for one the page didn't open from view, or
    /// too many: it's told that the window was refused.
    func window(from p: Page, _ c: WKWebViewConfiguration) -> WKWebView? {
        guard p === current else { return nil }
        let new = add(after: p)
        let w = new.become(windowOf: p, c)
        if !typing { show(new) }
        return w
    }

    func show(_ p: Page) {
        current = p
        recent.removeAll { $0 == p.id }
        recent.append(p.id)
        p.wake()
        rest()
        save()
    }

    /// The next tab along the bar, or the one before.
    func step(_ by: Int) {
        guard let i = all.firstIndex(where: { $0 === current }), all.indices.contains(i + by) else { return }
        show(all[i + by])
    }

    func close(_ p: Page) {
        guard let i = all.firstIndex(where: { $0 === p }) else { return }
        all.remove(at: i)
        recent.removeAll { $0 == p.id }
        let from = p.opener
        p.end()
        if all.isEmpty { _ = add() }
        if p === current { show(from.flatMap { f in all.first { $0 === f } } ?? recent.last.flatMap { id in all.first { $0.id == id } } ?? all.last!) }
        save()
    }

    /// All but the last few seen go to sleep. A page and a window that
    /// can talk to it only can while both are awake, so they sleep together.
    func rest(keeping most: Int? = nil) {
        let n = most ?? awake
        var keep = Set(recent.suffix(max(n, 1)) + all.filter { $0.web != nil && !$0.canSleep }.map(\.id)), more = true
        while more {
            more = false
            for p in all { if p.talks, let o = p.opener, keep.contains(p.id) != keep.contains(o.id) { keep.formUnion([p.id, o.id]); more = true } }
        }
        for p in all where !keep.contains(p.id) { p.sleep() }
    }

    // ---- The file ----

    private struct Saved: Codable { var tabs: [Page.Saved]; var current: UUID }

    /// Soon, and once for many changes.
    func save() {
        guard file != nil, restored, !saving else { return }
        saving = true
        Task { try? await Task.sleep(for: .seconds(1)); saving = false; saveNow() }
    }

    func saveNow() {
        guard let file, restored else { return }
        let coder = PropertyListEncoder()
        coder.outputFormat = .binary
        do {
            var dir = file.deletingLastPathComponent()
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            // Unreadable while the phone is locked, and never in a backup: it
            // says where you've been, and WebKit keeps sent forms in it.
            var alone = URLResourceValues()
            alone.isExcludedFromBackup = true
            try dir.setResourceValues(alone)
            try coder.encode(Saved(tabs: all.compactMap(\.saved), current: current.id)).write(to: file, options: [.atomic, .completeFileProtection])
        } catch { print("morph: the tabs weren't saved: \(error)") }
    }

    /// Last time's tabs; only the one on screen loads. If the file is there but
    /// can't be read (iOS may start the app on a locked phone), it's left alone
    /// and asking again tries again.
    func restore() {
        guard let file, !restored else { return }
        let data: Data
        do { data = try Data(contentsOf: file) } catch {
            restored = !FileManager.default.fileExists(atPath: file.path)
            return
        }
        restored = true
        guard let s = try? PropertyListDecoder().decode(Saved.self, from: data) else {
            let aside = file.appendingPathExtension("damaged")
            try? FileManager.default.removeItem(at: aside)
            try? FileManager.default.moveItem(at: file, to: aside)
            return
        }
        let old = s.tabs.map { t in let p = make(); p.tabs = self; p.restore(t); return p }
        guard !old.isEmpty else { return }
        // What was opened meanwhile stays, and stays on screen.
        all = old + all.filter { $0.url != nil }
        recent = old.map(\.id) + recent.filter { id in all.contains { $0.id == id } }
        show(all.first { $0 === current } ?? old.first { $0.id == s.current } ?? old.last!)
    }
}
