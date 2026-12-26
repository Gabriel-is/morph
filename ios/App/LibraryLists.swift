// Bookmarks and history in the tabs screen, and bringing them over.
import SwiftUI
import UniformTypeIdentifiers

struct BookmarkList: View {
    let library: Library
    /// Nil for the top.
    let folder: UUID?
    let open: (URL) -> Void
    @State private var problem: String?

    var body: some View {
        let all = folder.map { id in Self.children(of: id, in: library.bookmarks) ?? [] } ?? library.bookmarks
        List {
            ForEach(all) { b in
                if let u = b.url { PageRow(name: b.name, url: u) { open(u) } } else {
                    NavigationLink { BookmarkList(library: library, folder: b.id, open: open).navigationTitle(b.name) } label: { Label(b.name, systemImage: "folder") }
                }
            }
            .onDelete { gone in
                let ids = Set(gone.map { all[$0].id })
                do { try library.remove { ids.contains($0.id) } } catch { problem = error.localizedDescription }
            }
            if folder == nil { ImportButton(library: library) }
        }
        .overlay { if all.isEmpty, folder != nil { ContentUnavailableView("Empty folder", systemImage: "folder") } }
        .alert(problem ?? "", isPresented: Binding { problem != nil } set: { if !$0 { problem = nil } }) {}
    }

    private static func children(of id: UUID, in all: [Bookmark]) -> [Bookmark]? {
        for b in all { if b.id == id { return b.children }; if let c = b.children, let found = children(of: id, in: c) { return found } }
        return nil
    }
}

struct HistoryList: View {
    let library: Library
    let open: (URL) -> Void
    @State private var words = ""
    @State private var visits: [Visit] = []
    @State private var asking = false

    var body: some View {
        List {
            ForEach(visits) { v in PageRow(name: v.title, url: v.url, when: v.last) { open(v.url) } }
                .onDelete { for v in $0.map({ visits[$0] }) { library.forget(v.url) } }
            if words.isEmpty {
                ImportButton(library: library)
                if !visits.isEmpty { Button("Clear history", systemImage: "trash", role: .destructive) { asking = true } }
            }
        }
        .searchable(text: $words, prompt: "Search history")
        .onChange(of: "\(library.turns) \(words)", initial: true) { visits = library.history(words) }
        .confirmationDialog("Clear all history on this iPhone?", isPresented: $asking, titleVisibility: .visible) {
            Button("Clear history", role: .destructive) { library.forgetAll() }
        } message: { Text("Open tabs, bookmarks and sign-ins stay.") }
    }
}

private struct PageRow: View {
    let name: String, url: URL
    var when: Date?
    let go: () -> Void
    var body: some View {
        Button(action: go) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(name.isEmpty ? Address.site(url) : name)
                    Text(Address.shown(url)).font(.footnote).foregroundStyle(.secondary).truncationMode(.head)
                }
                .lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                if let when { Text(when, format: Calendar.current.isDateInToday(when) ? .dateTime.hour().minute() : .dateTime.month().day()).font(.footnote).foregroundStyle(.secondary) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

private struct ImportButton: View {
    let library: Library
    @State private var choosing = false
    @State private var busy = false
    @State private var result: String?

    var body: some View {
        Section {
            Button { choosing = true } label: { HStack { Label("Bring over from another browser", systemImage: "square.and.arrow.down"); if busy { Spacer(); ProgressView() } } }.disabled(busy)
        } footer: {
            Text("From Safari: open Settings > Apps > Safari > Export, then choose the file here. From a computer: save the browser's bookmarks as a file and send it to this iPhone.")
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.zip, .html, .json, .data]) { r in
            guard case .success(let file) = r else { return }
            busy = true
            Task { result = await library.bring(file); busy = false }
        }
        .alert(result ?? "", isPresented: Binding { result != nil } set: { if !$0 { result = nil } }) {}
    }
}

extension Library {
    /// Imports a file and says what came of it.
    func bring(_ file: URL) async -> String {
        do {
            let f = try await Found.read(file)
            let (marks, pages) = (try add(f.bookmarks), try add(f.history))
            func many(_ n: Int, _ one: String, _ more: String) -> String { "\(n.formatted()) \(n == 1 ? one : more)" }
            var say = marks + pages == 0 ? "Nothing new: it's all here already." : "Added \(many(marks, "bookmark", "bookmarks")) and \(many(pages, "page", "pages")) of history."
            if f.skipped > 0 { say += " Left out \(many(f.skipped, "bookmark that isn't a web page", "bookmarks that aren't web pages"))." }
            if file.pathExtension.lowercased() == "zip" { say += "\n\nSafari's export can also hold your passwords and cards, readable by anyone who gets the file. Morph didn't use them. Delete the file now, in the Files app." }
            return say
        } catch { return error.localizedDescription }
    }
}
