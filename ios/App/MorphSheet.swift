// The Morph sheet: change this page, see the original, keep it or stop.
import SwiftUI

struct MorphSheet: View {
    let page: Page
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let m = page.morph, site = m.site, kept = page.engine.morphs.kept[site]
        NavigationStack {
            List {
                Section {
                    LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 10) { ForEach(Look.all) { button($0) } }
                        .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                } footer: {
                    if let problem { Text(problem).foregroundStyle(.red) } else if let t = m.total, let n = m.matched, n < t {
                        Text(n == 0 ? "The morph you kept found nothing to change here. The site may have changed." : "\(n) of the \(t) things in the morph you kept are on this page.")
                    }
                }
                if m.on || m.again {
                    Section {
                        Toggle("Show the original", isOn: Binding { !page.morph.on } set: { page.showOriginal($0) })
                        Button("Undo all changes", systemImage: "arrow.uturn.backward") { Task { problem = await page.wear([], on: site) } }
                    }
                }
                if m.on, !(kept.map { m.has($0.calls) } ?? false), let k = try? Morphs.check(site: site, calls: m.calls) {
                    Section {
                        Button(kept == nil ? "Keep on \(site)" : "Keep this one on \(site)", systemImage: "pin") { act { try await page.keep(on: site) } }
                    } footer: { Text(k.question) }
                }
                if let kept {
                    Section { Button("Stop morphing \(site)", systemImage: "pin.slash", role: .destructive) { act { try await page.forget(on: site) } } } footer: { Text("You keep a morph here. \(kept.question)") }
                }
            }
            .navigationTitle(site.isEmpty ? "Morph" : site).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .onChange(of: site) { problem = nil }
    }

    private func button(_ look: Look) -> some View {
        let on = page.morph.on && look.isOn(page.morph)
        return Button {
            Task {
                // Tapping one that's on takes just that one off.
                let site = page.morph.site
                if on { problem = await page.wear(page.morph.calls.filter { !look.isOn(.init(["calls": [$0]])) }, on: site) } else { problem = await page.add(look, on: site) }
            }
        } label: {
            Label(look.id, systemImage: look.icon).frame(maxWidth: .infinity, minHeight: 52)
                .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                .background(on ? AnyShapeStyle(.tint) : AnyShapeStyle(Color(.secondarySystemGroupedBackground)), in: .rect(cornerRadius: 12))
        }
        .buttonStyle(.plain).disabled(page.morph.site.isEmpty).accessibilityAddTraits(on ? .isSelected : [])
    }

    private func act(_ go: @escaping () async throws -> Void) {
        Task { do { problem = nil; try await go() } catch { problem = error.localizedDescription } }
    }
}
