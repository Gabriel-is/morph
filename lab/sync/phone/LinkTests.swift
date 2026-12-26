// An iPhone app talks to a "Mac" (link/src/bin/mac.rs) over iroh.
import XCTest
@testable import Link

final class LinkTests: XCTestCase {
    private let env = ProcessInfo.processInfo.environment
    private var id: String { env["LINK_ID"]! }
    private var direct: String { env["LINK_DIRECT"]! }
    private var relay: String { env["LINK_RELAY"]! }

    private func attempt(_ what: String, _ id: String, _ direct: String, _ relay: String) -> String {
        let said = link(id, direct: direct, relay: relay)
        print("measured: \(what): \(said)")
        return said
    }

    func testDirectWithNoRelayAtAll() { XCTAssertTrue(attempt("direct", id, direct, "").hasPrefix("direct ")) }
    func testThroughOurOwnRelayOnly() { XCTAssertTrue(attempt("relay only", id, "", relay).hasPrefix("relay ")) }

    /// Knowing where the computer is isn't enough: it must hold the right key.
    func testAnImpostorIsRefused() {
        let other = "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6"
        XCTAssertNotEqual(id, other)
        XCTAssertTrue(attempt("wrong key", other, direct, "").hasPrefix("error "))
    }
}
