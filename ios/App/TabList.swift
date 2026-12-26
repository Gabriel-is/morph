// The tabs screen.
import SwiftUI

struct TabsScreen: View {
    let tabs: Tabs
    @State private var part = Part.tabs
    @Environment(\.dismiss) private var dismiss
    enum Part: String, CaseIterable { case tabs = "Tabs", bookmarks = "Bookmarks", history = "History" }

    var body: some View {
        let library = tabs.current.engine.library
        NavigationStack {
            Group {
                switch part {
                case .tabs: TabList(tabs: tabs) { dismiss() }
                case .bookmarks: BookmarkList(library: library, folder: nil, open: go)
                case .history: HistoryList(library: library, open: go)
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .principal) { Picker("Show", selection: $part) { ForEach(Part.allCases, id: \.self) { Text($0.rawValue) } }.pickerStyle(.segmented) }
            }
        }
        .alert(library.said ?? "", isPresented: Binding { library.said != nil } set: { if !$0 { library.said = nil } }) {}
    }

    private func go(_ u: URL) { tabs.open(u); dismiss() }
}

private struct TabList: View {
    let tabs: Tabs
    let done: () -> Void

    var body: some View {
        ScrollViewReader { list in
            List {
                ForEach(tabs.all, id: \.id) { p in
                    row(p).listRowBackground(p === tabs.current ? Color(.tertiarySystemFill) : nil)
                }
                .onDelete { for p in $0.map({ tabs.all[$0] }) { tabs.close(p) } }
            }
            .onAppear { list.scrollTo(tabs.current.id) }
        }
        .toolbar { ToolbarItem(placement: .bottomBar) { Button("New tab", systemImage: "plus") { tabs.open(); done() }.labelStyle(.titleAndIcon) } }
    }

    private func row(_ p: Page) -> some View {
        HStack(spacing: 12) {
            Button { tabs.show(p); done() } label: {
                HStack(spacing: 12) {
                    Text(Address.site(p.url).first.map { String($0).uppercased() } ?? "+").font(.headline).frame(width: 36, height: 36)
                        .background(Color(.secondarySystemFill), in: .rect(cornerRadius: 8)).accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(p.url == nil ? "New tab" : p.title.isEmpty ? Address.name(p.url) : p.title)
                        // A page picks its title, not its address.
                        if p.url != nil { Text(Address.warning(p.url) + Address.name(p.url)).font(.footnote).foregroundStyle(.secondary).truncationMode(.head) }
                    }
                    .lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(.rect)
            }
            .accessibilityAddTraits(p === tabs.current ? .isSelected : [])
            Button("Close", systemImage: "xmark") { tabs.close(p) }
                .labelStyle(.iconOnly).font(.footnote).foregroundStyle(.secondary).frame(width: 44, height: 44)
        }
        .buttonStyle(.plain)
    }
}
