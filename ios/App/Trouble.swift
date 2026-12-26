// Why there's no page, in plain words.
import Foundation

enum Trouble: Equatable {
    case offline, notFound(String), noAnswer(String), notSafe(String), crashed(String), sentForm(String), noBlocking, other(String)

    /// Nil when nothing is wrong: the person or the page went elsewhere.
    init?(_ error: Error, asked: URL?) {
        let e = error as NSError
        let site = Address.shown((e.userInfo[NSURLErrorFailingURLErrorKey] as? URL) ?? asked)
        guard e.domain == NSURLErrorDomain else {
            // WebKit's "frame load interrupted": a download, or a link it won't open.
            if e.domain == "WebKitErrorDomain", e.code == 102 { return nil }
            self = .other(e.localizedDescription)
            return
        }
        switch e.code {
        case NSURLErrorCancelled: return nil
        case NSURLErrorNotConnectedToInternet, NSURLErrorDataNotAllowed, NSURLErrorInternationalRoamingOff: self = .offline
        case NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed: self = .notFound(site)
        case NSURLErrorCannotConnectToHost, NSURLErrorTimedOut, NSURLErrorNetworkConnectionLost: self = .noAnswer(site)
        case NSURLErrorSecureConnectionFailed, NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted,
             NSURLErrorServerCertificateHasUnknownRoot, NSURLErrorServerCertificateNotYetValid, NSURLErrorClientCertificateRejected, NSURLErrorClientCertificateRequired:
            self = .notSafe(site)
        default: self = .other(e.localizedDescription)
        }
    }

    var title: String {
        switch self {
        case .offline: "You're offline"
        case .notFound: "No such site"
        case .noAnswer: "The site isn't answering"
        case .notSafe: "This connection isn't safe"
        case .crashed: "This page keeps stopping"
        case .sentForm: "Send the form again?"
        case .noBlocking: "Tracker blocking didn't start"
        case .other: "The page didn't open"
        }
    }

    var words: String {
        switch self {
        case .offline: "Check Wi-Fi or mobile data, then try again."
        case .notFound(let site): "There's no site called \(site). Check the spelling."
        case .noAnswer(let site): "\(site) may be down, or your connection may be slow."
        case .notSafe(let site): "Morph can't be sure this is really \(site), so it stopped before opening the page."
        case .crashed(let site): "\(site) stopped twice in a row. It may need more memory than your phone can spare."
        case .sentForm(let site): "This page is \(site)'s answer to a form. Opening it again sends the form again, and that could order or pay twice."
        case .noBlocking: "Morph doesn't open pages without it. Try again; if that doesn't help, install Morph again."
        case .other(let why): why
        }
    }

    var retry: String { if case .sentForm = self { "Send again" } else { "Try again" } }

    /// There's no way past a connection that isn't safe.
    var canRetry: Bool { if case .notSafe = self { false } else { true } }
}
