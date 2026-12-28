// The screen: the page, and one bar at the bottom.
import SwiftUI
import WebKit

struct Browser: View {
    let tabs: Tabs
    @State private var typing = false
    @State private var choosing = false
    @State private var changing = false

    var body: some View {
        let page = tabs.current, library = page.engine.library
        VStack(spacing: 0) {
            ZStack {
                Color(.systemBackground)
                if let t = page.trouble { TroubleView(trouble: t) { page.reload() } } else if page.url != nil, !page.covered, let web = page.web { WebPage(web: web).id(ObjectIdentifier(web)) }
            }
            if page.loading { ProgressView(value: page.progress).progressViewStyle(.linear).frame(height: 2) } else { Divider() }
            Bar(tabs: tabs, page: page, typing: $typing, choosing: $choosing, changing: $changing)
        }
        // Typing in a page: the keyboard covers the bar, to leave the page more room.
        .ignoresSafeArea(typing ? [] : .keyboard, edges: .bottom)
        .onChange(of: page.id, initial: true) { if !choosing { typing = page.url == nil } }
        .onChange(of: typing) { _, t in tabs.typing = t }
        // A blank tab is ready to type in, once the list is out of the way.
        .sheet(isPresented: $choosing, onDismiss: { typing = tabs.current.url == nil }) { TabsScreen(tabs: tabs) }
        .sheet(isPresented: $changing) {
            MorphSheet(page: page).presentationDetents([.medium, .large]).presentationBackgroundInteraction(.enabled(upThrough: .medium))
        }
        .onChange(of: page.id) { changing = false }
        // The tabs screen shows it itself.
        .alert(library.said ?? "", isPresented: Binding { !choosing && library.said != nil } set: { if !$0 { library.said = nil } }) {}
    }
}

private struct WebPage: UIViewRepresentable {
    let web: WKWebView
    func makeUIView(context _: Context) -> WKWebView { web }
    func updateUIView(_: WKWebView, context _: Context) {}
}

private struct Bar: View {
    let tabs: Tabs
    let page: Page
    @Binding var typing: Bool
    @Binding var choosing: Bool
    @Binding var changing: Bool
    @GestureState private var held = false
    @State private var text = ""
    @State private var selection: TextSelection?
    @State private var refused = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if page.bar.small, !typing {
                Button { page.showBar() } label: { HStack(spacing: 6) { name; if page.morph.on { Label("Remixed", systemImage: "wand.and.stars").fixedSize() } }.font(.caption).frame(maxWidth: .infinity).padding(.vertical, 4).contentShape(.rect) }
                    .accessibilityHint("Shows the whole bar")
            } else {
                HStack(spacing: 12) {
                    if !typing {
                        Button("Back", systemImage: "chevron.left") { page.back() }
                            .labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44).disabled(!page.hasBack)
                    }
                    address
                    if !typing, page.url != nil { morph }
                    if typing, page.url != nil { Button("Cancel") { focused = false } } else { count }
                }
                .padding(.horizontal, 12).padding(.vertical, 6)
            }
        }
        .foregroundStyle(.primary)
        .background(.bar)
        .animation(.snappy(duration: 0.2), value: page.bar.small)
        .animation(.snappy(duration: 0.2), value: typing)
        // Along the bar, to the next tab. Not while typing: there it moves the cursor.
        .highPriorityGesture(DragGesture(minimumDistance: 25).onEnded { d in if let by = Swipe.step(d.translation) { tabs.step(by) } }, including: typing ? .subviews : .all)
        .onChange(of: typing, initial: true) { _, t in if t { edit() } else { focused = false } }
        .onChange(of: page.id) { if typing { edit() } }
        .onChange(of: focused) { _, f in if !f { typing = false } }
    }

    /// Tap to change the page, hold to see the original. It says so when the
    /// page is changed; the page can't cover or fake it here.
    private var morph: some View {
        VStack(spacing: 1) {
            Image(systemName: page.morph.on ? "wand.and.stars" : page.morph.again ? "wand.and.stars.inverse" : "wand.and.rays").font(.body)
            if page.morph.on || page.morph.again { Text(page.morph.on ? "Remixed" : "Original").font(.system(size: 9, weight: .semibold)) }
        }
        .foregroundStyle(page.morph.on ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
        .frame(width: 50, height: 44).background(page.morph.on ? AnyShapeStyle(.tint) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 12)).contentShape(.rect)
        .onTapGesture { changing = true }
        // Letting go resets it, and so does anything that interrupts the hold.
        .gesture(LongPressGesture(minimumDuration: 0.3).sequenced(before: DragGesture(minimumDistance: 0)).updating($held) { v, held, _ in if case .second = v { held = true } })
        .onChange(of: held) { _, h in page.peek(h) }
        // The bar can shrink, or show another tab, during a hold.
        .onDisappear { page.peek(false) }
        .id(page.id)
        .accessibilityElement().accessibilityAddTraits(.isButton).accessibilityAction { changing = true }
        .accessibilityLabel(page.morph.on ? "Morph. This page is remixed" : page.morph.again ? "Morph. This is the original" : "Morph this page")
    }

    /// Tap for the tabs, hold for a new one.
    private var count: some View {
        Menu {
            Button("New tab", systemImage: "plus") { tabs.open() }
            if let u = page.url, Library.isPage(u) {
                let library = page.engine.library, has = library.has(u)
                Button(has ? "Remove bookmark" : "Bookmark this page", systemImage: has ? "bookmark.slash" : "bookmark") { library.toggle(u, page.name(of: u)) }
            }
            if page.url != nil { Button("Close this tab", systemImage: "xmark", role: .destructive) { tabs.close(page) } }
        } label: {
            Text(tabs.all.count > 99 ? "∞" : "\(tabs.all.count)").font(.footnote.weight(.semibold)).monospacedDigit().frame(width: 24, height: 24)
                .overlay { RoundedRectangle(cornerRadius: 6).stroke(lineWidth: 1.5) }.frame(width: 44, height: 44).contentShape(.rect)
        } primaryAction: { focused = false; choosing = true }
        .accessibilityLabel("Tabs, \(tabs.all.count) open")
    }

    private var address: some View {
        ZStack {
            if typing {
                TextField("Address or search", text: $text, selection: $selection)
                    .keyboardType(.webSearch).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .focused($focused).submitLabel(.go).onSubmit(go)
                    .onChange(of: text) { refused = false }
                    .padding(.horizontal, 12)
            } else {
                HStack(spacing: 0) {
                    Button { typing = true } label: { name.frame(maxWidth: .infinity, maxHeight: .infinity).padding(.leading, 44).contentShape(.rect) }
                        .accessibilityLabel(page.url == nil ? "Address or search" : "Address, \(Address.warning(page.url))\(Address.name(page.url))")
                    Button(page.loading ? "Stop" : "Reload", systemImage: page.loading ? "xmark" : "arrow.clockwise") { if page.loading { page.stop() } else { page.reloadTapped() } }
                        .labelStyle(.iconOnly).font(.footnote).frame(width: 44, height: 44).opacity(page.url == nil ? 0 : 1).disabled(page.url == nil || page.asking)
                }
            }
        }
        .frame(height: 44)
        .background(Color(.secondarySystemBackground), in: .capsule)
        .overlay { if refused { Capsule().stroke(.red) } }
        .accessibilityElement(children: .contain)
    }

    /// A long name loses its start, never its end: the end says whose site it
    /// is. A site can choose a long name, so it can't push the warning out.
    private var name: some View {
        HStack(spacing: 0) {
            Text(Address.warning(page.url)).fixedSize()
            Text(page.url == nil ? "Address or search" : Address.name(page.url)).truncationMode(.head)
        }
        .lineLimit(1).foregroundStyle(page.url == nil ? .secondary : .primary)
    }

    /// The whole address, selected, so typing replaces it.
    private func edit() {
        text = page.url?.absoluteString ?? ""
        refused = false
        focused = true
        selection = text.isEmpty ? nil : TextSelection(range: text.startIndex..<text.endIndex)
    }

    private func go() {
        if page.go(text) { focused = false } else { refused = !text.isEmpty; focused = true }
    }
}

private struct TroubleView: View {
    let trouble: Trouble
    let retry: () -> Void
    var body: some View {
        ContentUnavailableView {
            Label(trouble.title, systemImage: trouble == .offline ? "wifi.slash" : "exclamationmark.triangle")
        } description: { Text(trouble.words) } actions: {
            if trouble.canRetry { Button(trouble.retry, action: retry).buttonStyle(.borderedProminent) }
        }
    }
}

enum Swipe {
    /// Which way a drag along the bar goes: left is on to the next tab.
    static func step(_ d: CGSize) -> Int? { abs(d.width) > 50 && abs(d.width) > 2 * abs(d.height) ? (d.width < 0 ? 1 : -1) : nil }
}
