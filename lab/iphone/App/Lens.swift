// A kept morph: the same file, in the same place, as on the Mac
// (`<profile>/lenses/<site>.json`). lens.js checks what it may do.
import WebKit

struct Lens {
    var site: String
    var calls: [[String: Any]]

    static func all(in profile: URL) -> [Lens] {
        let files = (try? FileManager.default.contentsOfDirectory(at: profile.appending(path: "lenses"), includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension == "json" }.compactMap(read)
    }

    static func read(_ file: URL) -> Lens? {
        guard let data = try? Data(contentsOf: file), let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              o["version"] as? Int == 1, let site = o["site"] as? String, let calls = o["calls"] as? [[String: Any]], !calls.isEmpty else { return nil }
        return Lens(site: site, calls: calls)
    }

    static func file(_ site: String, in profile: URL) -> URL {
        let name = String(site.map { ":[]/".contains($0) ? "+" : $0 })
        return profile.appending(path: "lenses/\(name).json")
    }

    func save(in profile: URL) throws {
        let file = Self.file(site, in: profile)
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let data = try JSONSerialization.data(withJSONObject: ["version": 1, "site": site, "calls": calls], options: [.prettyPrinted, .sortedKeys])
        try data.write(to: file, options: .atomic)
    }

    static func forget(_ site: String, in profile: URL) {
        let file = Self.file(site, in: profile), old = file.appendingPathExtension("forgotten")
        try? FileManager.default.removeItem(at: old)
        try? FileManager.default.moveItem(at: file, to: old)
    }

    /// The same wrapper as crates/shell/src/lenses.rs.
    static func script(_ kept: [Lens]) -> String? {
        guard !kept.isEmpty else { return nil }
        let sites = kept.map { [$0.site, ["kept": $0.calls, "id": $0.site] as [String: Any]] as [Any] }
        guard let data = try? JSONSerialization.data(withJSONObject: sites) else { return nil }
        // U+2028/9 are fine in JSON and, since ES2019, in scripts too.
        return "(() => { if (top !== self || !/^https?:$/.test(location.protocol)) return; const kept = new Map(\(String(decoding: data, as: UTF8.self))).get(location.host); if (kept) (\(Engine.lensJS))(kept); })()"
    }
}

extension WKWebView {
    /// Run lens.js on the page, in Morph's world.
    @discardableResult func lens(_ payload: [String: Any]) async throws -> [String: Any] {
        let r = try await callAsyncJavaScript("return (\(Engine.lensJS))(payload)", arguments: ["payload": payload], in: nil, contentWorld: Engine.world)
        return r as? [String: Any] ?? [:]
    }
}
