// A small file that must not get lost.
import Foundation

@MainActor final class KeptFile {
    let url: URL
    /// Until the file has been read, writing would replace what's in it.
    private(set) var settled = false

    init(_ url: URL) { self.url = url }

    /// Hands over what's in the file, once. If it's there but can't be read
    /// (iOS may start the app on a locked phone), it's left alone and asking
    /// again tries again. If `use` can't make sense of it, it's put aside.
    func read(_ use: (Data) throws -> Void) {
        guard !settled else { return }
        let data: Data
        do { data = try Data(contentsOf: url) } catch {
            settled = !FileManager.default.fileExists(atPath: url.path)
            return
        }
        settled = true
        do { try use(data) } catch {
            print("morph: \(url.lastPathComponent) is damaged and put aside: \(error)")
            let aside = url.appendingPathExtension("damaged")
            try? FileManager.default.removeItem(at: aside)
            try? FileManager.default.moveItem(at: url, to: aside)
        }
    }

    /// Whole or not at all, and unreadable while the phone is locked.
    func write(_ data: Data) throws {
        guard settled else { throw CocoaError(.fileWriteNoPermission) }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: [.atomic, .completeFileProtection])
    }
}

extension URL {
    /// Says where you've been, so it stays on this phone. For a folder.
    func keepOutOfBackups() throws {
        var alone = URLResourceValues(), dir = self
        alone.isExcludedFromBackup = true
        try dir.setResourceValues(alone)
    }
}
