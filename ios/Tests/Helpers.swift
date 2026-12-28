import Network
import WebKit
import XCTest
@testable import Morph

let port = UInt16(ProcessInfo.processInfo.environment["MORPH_PORT"] ?? "") ?? 0
let site = "news.morph.test"

/// What the tests share: a proxy to the fixture server, and pages in a window.
@MainActor class PhoneTests: XCTestCase {
    override func setUp() async throws { try await tell("__clear") }

    // ---- Helpers ----

    struct Request: Decodable { let host, path, query, method, cookie, body: String; let ws: Bool }

    @discardableResult func tell(_ path: String) async throws -> Data { try await URLSession.shared.data(from: URL(string: "http://127.0.0.1:\(port)/\(path)")!).0 }
    func arrived() async throws -> [Request] { try JSONDecoder().decode([Request].self, from: await tell("__log")) }

    /// Every request goes to the fixture server.
    func engine(rules: URL? = Bundle.main.url(forResource: "Rules", withExtension: nil), home: URL? = nil) -> Engine {
        let store = WKWebsiteDataStore.nonPersistent()
        store.proxyConfigurations = [ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: .init(rawValue: port)!))]
        return Engine(rules: rules, store: store, home: home ?? folder())
    }

    func folder() -> URL {
        let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    func page(_ e: Engine) -> TestPage {
        let p = TestPage(e)
        addTeardownBlock { @MainActor in p.end() }
        return p
    }

    /// The first page in a new simulator, on a busy Mac, has taken over 20 s.
    func until(_ what: String, _ seconds: Double = 60, _ ok: () async throws -> Bool) async throws {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end { if try await ok() { return }; try await Task.sleep(for: .milliseconds(10)) }
        XCTFail("waited \(seconds) s for \(what)")
        throw CancellationError()
    }

    func value(_ p: Page, _ s: String) async throws -> Any? { try await p.web!.callAsyncJavaScript("return \(s)", arguments: [:], in: nil, contentWorld: .page) }
    func js(_ p: Page, _ s: String) async throws { _ = try await p.web!.callAsyncJavaScript(s, arguments: [:], in: nil, contentWorld: .page) }
}

/// A page that trusts the fixture server's own certificate, in a window so it's
/// drawn as it would be.
@MainActor final class TestPage: Page {
    var trusting = true

    override func attach(_ w: WKWebView) {
        super.attach(w)
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        scene.windows.first!.rootViewController!.view.addSubview(w)
    }

    @objc(webView:didReceiveAuthenticationChallenge:completionHandler:)
    func webView(_: WKWebView, didReceive c: URLAuthenticationChallenge, completionHandler done: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        if trusting, let t = c.protectionSpace.serverTrust { done(.useCredential, URLCredential(trust: t)) } else { done(.performDefaultHandling, nil) }
    }
}
