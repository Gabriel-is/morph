// What the person types in the bar, and what the bar shows.
import Foundation

enum Address {
    /// The page for what was typed: an address if it reads like one, else a
    /// search. Nil for nothing, and for addresses that aren't web pages.
    static func url(for typed: String) -> URL? {
        let t = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return nil }
        if let scheme = scheme(of: t) {
            guard ["http", "https"].contains(scheme), let u = URL(string: t), u.host()?.isEmpty == false else { return nil }
            return u
        }
        if readsLikeAnAddress(t), let u = URL(string: "https://\(t)"), u.host()?.isEmpty == false { return u }
        var search = URLComponents(string: "https://duckduckgo.com/")!
        search.queryItems = [URLQueryItem(name: "q", value: t)]
        // A plus sign in a query means a space, and URLComponents leaves it.
        search.percentEncodedQuery = search.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return search.url
    }

    /// "https" in "https://a.test", "javascript" in "javascript:alert(1)".
    /// Not a host with a port ("localhost:3000"), nor a search with a colon
    /// ("site:a.test cats").
    private static func scheme(of t: String) -> String? {
        guard let m = t.prefixMatch(of: /([A-Za-z][A-Za-z0-9+.\-]*):(\/\/)?/) else { return nil }
        let name = m.1.lowercased()
        return m.2 != nil || ["javascript", "data", "file", "blob", "about"].contains(name) ? name : nil
    }

    private static func readsLikeAnAddress(_ t: String) -> Bool {
        guard !t.contains(where: \.isWhitespace) else { return false }
        let host = t.prefix { !"/?#".contains($0) }
        guard !host.contains("@") else { return false } // an e-mail address
        let name = host.replacing(/:\d+$/, with: "")
        if name.lowercased() == "localhost" { return true }
        let parts = name.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count > 1, !parts.contains("") else { return false }
        // 192.168.1.1 is an address, 3.14 isn't.
        if parts.allSatisfy({ UInt8($0) != nil }) { return parts.count == 4 }
        return parts.last!.count > 1 && parts.last!.contains(where: \.isLetter)
    }

    /// The name in the bar. A page without a site of its own says what it is.
    static func name(_ url: URL?) -> String {
        let site = site(url)
        return !site.isEmpty ? site : url?.scheme == "about" ? "about:blank" : url?.scheme.map { "\($0): page" } ?? ""
    }

    /// The site's name, for sentences. "Not secure" when anyone on the way can
    /// read or change the page.
    static func shown(_ url: URL?) -> String { warning(url) + site(url) }

    static func site(_ url: URL?) -> String {
        guard let url, let host = url.host(), !host.isEmpty else { return "" }
        return (host.hasPrefix("www.") ? String(host.dropFirst(4)) : host) + (url.port.map { ":\($0)" } ?? "")
    }

    /// The site as morphs name it, the same as a page's `location.host`.
    static func host(_ url: URL?) -> String {
        guard let url, let usual = ["http": 80, "https": 443][url.scheme?.lowercased() ?? ""], let host = url.host()?.lowercased() else { return "" }
        let name = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        return name + (url.port.flatMap { $0 == usual ? nil : ":\($0)" } ?? "")
    }

    /// The address a page says it has. WebKit allows names that `URL` doesn't,
    /// such as "a{b.test". No name at all is better than an earlier guess.
    static func said(_ s: Any) -> URL {
        let s = s as? String ?? ""
        return URL(string: s) ?? s.addingPercentEncoding(withAllowedCharacters: .urlFragmentAllowed.union(.init(charactersIn: "%#[]"))).flatMap { URL(string: $0) } ?? URL(string: "about:blank")!
    }

    static func warning(_ url: URL?) -> String { site(url).isEmpty || url?.scheme == "https" ? "" : "Not secure · " }
}
