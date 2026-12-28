// A one-off look at how this iOS treats a form that would be sent again.
import WebKit
import XCTest
@testable import Morph

@MainActor final class FormCheck: PhoneTests {
    func testWhatHappens() async throws {
        print("measured: iOS \(UIDevice.current.systemVersion)")
        for (name, back, pause) in [("wakes on it", false, 0), ("wakes on it, a second later", false, 1), ("goes back to it", true, 1), ("goes back to it, 5 s later", true, 5), ("reload", false, -1)] {
            _ = try await tell("__clear")
            let e = engine()
            let t = Tabs(file: nil) { TestPage(e) }
            t.awake = 1
            let p = t.current
            func go(_ path: String) async throws {
                p.go("https://\(site)\(path)")
                try await until(path) { p.web?.url?.absoluteString.hasSuffix(path) == true && !p.loading && !p.title.isEmpty }
            }
            let before = try await arrived().filter { $0.method == "POST" }.count
            try await go("/form")
            try await js(p, "document.forms[0].submit()")
            try await until("the order") { p.title == "/order" && !p.loading }
            if back { try await go("/page?t=C") }
            print("measured: \(name): ----")
            if pause < 0 {
                p.reload()
            } else {
                try await Task.sleep(for: .seconds(pause))
                t.open()
                await e.store.removeData(ofTypes: [WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache], modifiedSince: .distantPast)
                t.show(p)
                if back {
                    try await until("C") { p.web != nil && p.title == "C" && !p.loading }
                    p.back()
                }
            }
            try await Task.sleep(for: .seconds(6))
            let sent = try await arrived().filter { $0.method == "POST" }.count - before
            print("measured: \(name): sent \(sent) times, asked \(p.trouble.map { "\($0)" } ?? "nothing"), title \(p.title), at \(p.web?.url?.absoluteString ?? "none"), loading \(p.loading)")
            for q in t.all { (q as? TestPage)?.end() }
        }
    }
}
