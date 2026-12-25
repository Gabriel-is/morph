import SwiftUI
import UniformTypeIdentifiers
import WebKit

@main struct MorphApp: App {
    @State private var tabs = Tabs(.shared)
    @State private var ready = false
    @Environment(\.scenePhase) private var phase
    /// The tests make their own web views.
    private let testing = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil

    var body: some Scene {
        WindowGroup {
            Group { if ready { Browser(tabs: tabs) } else { ProgressView("Loading tracker rules…") } }
                .task {
                    guard !testing, !ready else { return }
                    await Engine.shared.start()
                    for t in Engine.shared.timings { print("morph: \(t.list): \(t.compiled ? "compiled" : "loaded") in \(t.ms) ms") }
                    tabs.restore()
                    if let u = UserDefaults.standard.string(forKey: "url") { tabs.open().go(u) } // launch argument: -url https://…
                    ready = true
                }
        }
        .onChange(of: phase) { _, p in if p != .active, ready { tabs.saveNow() } }
    }
}

struct Page: UIViewRepresentable {
    let web: WKWebView
    func makeUIView(context _: Context) -> WKWebView { web }
    func updateUIView(_: WKWebView, context _: Context) {}
}

struct Browser: View {
    @Bindable var tabs: Tabs
    @State private var address = ""
    @State private var sheet: Sheet?
    @State private var asking = false
    @FocusState private var typing: Bool

    enum Sheet: String, Identifiable { case tabs, library; var id: String { rawValue } }

    var body: some View {
        let tab = tabs.tab
        VStack(spacing: 0) {
            if let p = tabs.engine.problem { Text(p).font(.footnote).padding(8).frame(maxWidth: .infinity).background(.red).foregroundStyle(.white) }
            ZStack(alignment: .bottomTrailing) {
                if let tab, let web = tab.web { Page(web: web).id(tab.id) } else { ContentUnavailableView("Morph", systemImage: "wand.and.stars", description: Text("Type an address or a search below.")) }
                if let tab, tab.remixed || tab.shelved { mark(tab) }
            }
            if let f = tab?.failed { Text(f).font(.footnote).foregroundStyle(.red).padding(6) }
            if let tab, tab.progress < 1 { ProgressView(value: tab.progress) } else { Divider() }
            bar(tab)
        }
        .onChange(of: tab?.url, initial: true) { _, u in if !typing { address = u?.absoluteString ?? "" } }
        .onChange(of: typing) { _, t in if !t { address = tabs.tab?.url?.absoluteString ?? "" } }
        .sheet(item: $sheet) { s in if s == .tabs { TabList(tabs: tabs) } else { LibraryView(tabs: tabs) } }
        .confirmationDialog("Keep this morph on \(tab?.url?.host() ?? "this site")?", isPresented: $asking, titleVisibility: .visible) {
            Button("Keep it") { Task { await tab?.keep() } }
            Button("Not now", role: .cancel) {}
        } message: { Text("Morph will change the site this way on every visit. A morph can't run scripts or send anything.") }
    }

    /// Drawn by the app, so the page can't cover or remove it.
    private func mark(_ tab: Tab) -> some View {
        Button { Task { if tab.remixed { await tab.showOriginal() } else { await tab.showMorph() } } } label: {
            Label(tab.remixed ? "Remixed · Show original" : "Original · Show remix", systemImage: "wand.and.stars").font(.footnote.weight(.medium)).padding(.horizontal, 12).padding(.vertical, 8)
        }
        .background(.regularMaterial, in: .capsule).padding(12)
    }

    private func bar(_ tab: Tab?) -> some View {
        HStack(spacing: 16) {
            Button("Back", systemImage: "chevron.left") { tab?.web?.goBack() }.disabled(tab?.canGoBack != true)
            TextField("Address or search", text: $address)
                .textFieldStyle(.roundedBorder).keyboardType(.webSearch).textInputAutocapitalization(.never).autocorrectionDisabled()
                .focused($typing).submitLabel(.go)
                .onSubmit { let t = address; typing = false; (tabs.tab ?? tabs.open()).go(t) }
            Menu("Morph", systemImage: "wand.and.stars") {
                Section("Change this page") { ForEach(Look.all) { l in Button(l.id) { Task { await tab?.morph(l) } } } }
                if tab?.remixed == true {
                    Button("Keep on this site…", systemImage: "pin") { asking = true }
                    Button("Stop morphing this site", systemImage: "pin.slash", role: .destructive) { Task { await tab?.forget() } }
                }
            }.disabled(tab?.web == nil)
            Button("Library", systemImage: "book") { sheet = .library }
            Button("Tabs", systemImage: "square.on.square") { sheet = .tabs }
        }
        .labelStyle(.iconOnly).font(.title3).padding(.horizontal).padding(.vertical, 10)
    }
}

struct TabList: View {
    @Bindable var tabs: Tabs
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                ForEach(tabs.all) { t in
                    Button { tabs.show(t); dismiss() } label: {
                        VStack(alignment: .leading) {
                            Text(t.title.isEmpty ? t.url?.host() ?? "New tab" : t.title).lineLimit(1).fontWeight(t.id == tabs.current ? .semibold : .regular)
                            Text(t.web == nil && t.url != nil ? "\(t.url?.host() ?? "") · asleep" : t.url?.host() ?? "").font(.footnote).foregroundStyle(.secondary)
                        }
                    }.foregroundStyle(.primary)
                }
                .onDelete { for t in $0.map({ tabs.all[$0] }) { tabs.close(t) } }
            }
            .navigationTitle("Tabs")
            .toolbar { Button("New tab", systemImage: "plus") { tabs.open(); dismiss() } }
        }
    }
}

struct LibraryView: View {
    @Bindable var tabs: Tabs
    @Environment(\.dismiss) private var dismiss
    @State private var marks: [Bookmark] = []
    @State private var visited: [Visited] = []
    var body: some View {
        NavigationStack {
            List {
                if marks.isEmpty, visited.isEmpty { ContentUnavailableView("Nothing here yet", systemImage: "book", description: Text("Bookmarks and history come from Morph on your Mac.")) }
                if !marks.isEmpty { Section("Bookmarks") { OutlineGroup(marks, children: \.children) { b in row(b.name, b.url) } } }
                if !visited.isEmpty { Section("History") { ForEach(visited) { v in row(v.title.isEmpty ? v.url.absoluteString : v.title, v.url) } } }
            }
            .navigationTitle("Library")
            .task {
                marks = (try? Library.bookmarks(tabs.engine.profile.appending(path: "Bookmarks"))) ?? []
                visited = (try? Library.history(tabs.engine.profile.appending(path: "History"))) ?? []
            }
        }
    }
    @ViewBuilder private func row(_ name: String, _ url: URL?) -> some View {
        if let url { Button { tabs.open(url); dismiss() } label: { VStack(alignment: .leading) { Text(name).lineLimit(1); Text(url.host() ?? "").font(.footnote).foregroundStyle(.secondary) } }.foregroundStyle(.primary) } else { Label(name, systemImage: "folder") }
    }
}
