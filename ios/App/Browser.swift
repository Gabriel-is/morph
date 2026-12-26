// The screen: the page, and one bar at the bottom.
import SwiftUI
import WebKit

struct Browser: View {
    let page: Page
    @State private var typing = false

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                Color(.systemBackground)
                if let t = page.trouble { TroubleView(trouble: t) { page.reload() } } else if page.url != nil { WebPage(web: page.web) }
            }
            if page.loading { ProgressView(value: page.progress).progressViewStyle(.linear).frame(height: 2) } else { Divider() }
            Bar(page: page, typing: $typing)
        }
        // Typing in a page: the keyboard covers the bar, to leave the page more room.
        .ignoresSafeArea(typing ? [] : .keyboard, edges: .bottom)
        .onAppear { typing = page.url == nil }
    }
}

private struct WebPage: UIViewRepresentable {
    let web: WKWebView
    func makeUIView(context _: Context) -> WKWebView { web }
    func updateUIView(_: WKWebView, context _: Context) {}
}

private struct Bar: View {
    let page: Page
    @Binding var typing: Bool
    @State private var text = ""
    @State private var selection: TextSelection?
    @State private var refused = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if page.bar.small, !typing {
                Button { page.showBar() } label: { name.font(.caption).frame(maxWidth: .infinity).padding(.vertical, 4).contentShape(.rect) }
                    .accessibilityHint("Shows the whole bar")
            } else {
                HStack(spacing: 12) {
                    if !typing {
                        Button("Back", systemImage: "chevron.left") { page.back() }
                            .labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44).disabled(!page.hasBack)
                    }
                    address
                    if typing, page.url != nil { Button("Cancel") { focused = false } }
                }
                .padding(.horizontal, 12).padding(.vertical, 6)
            }
        }
        .foregroundStyle(.primary)
        .background(.bar)
        .animation(.snappy(duration: 0.2), value: page.bar.small)
        .animation(.snappy(duration: 0.2), value: typing)
        .onChange(of: typing, initial: true) { _, t in if t { edit() } }
        .onChange(of: focused) { _, f in if !f { typing = false } }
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
                        .accessibilityLabel(page.url == nil ? "Address or search" : "Address, \(Address.shown(page.url))")
                    Button(page.loading ? "Stop" : "Reload", systemImage: page.loading ? "xmark" : "arrow.clockwise") { if page.loading { page.stop() } else { page.reload() } }
                        .labelStyle(.iconOnly).font(.footnote).frame(width: 44, height: 44).opacity(page.url == nil ? 0 : 1).disabled(page.url == nil)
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
            Text(page.url == nil ? "Address or search" : Address.site(page.url)).truncationMode(.head)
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
            if trouble.canRetry { Button("Try again", action: retry).buttonStyle(.borderedProminent) }
        }
    }
}
