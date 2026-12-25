// A few ready-made morphs, to try without an agent. Each is only data, the
// same as one an agent makes on the Mac.
struct Look: Identifiable {
    let id: String
    var css: String
    var changes: [[String: Any]] = []

    static let all = [
        Look(id: "Dark", css: "html, body { background: #14161a !important } body * { background-color: transparent !important; color: #e8e6e3 !important; border-color: #3a3d42 !important } a, a * { color: #8ab4f8 !important } img, video { filter: brightness(.85) }"),
        Look(id: "Sepia reader", css: "html, body { background: #f4ecd8 !important } body * { background-color: transparent !important; color: #43382b !important; font-family: Georgia, serif !important; line-height: 1.65 !important } a, a * { color: #8a4b14 !important }"),
        Look(id: "Bigger text", css: "body p, body li, body td, body a, body span { font-size: 1.15em !important; line-height: 1.6 !important }"),
        Look(id: "Just the page", css: "main, article { max-width: 100% !important }", changes: ["aside", "footer", "[role=\"complementary\"]", "[role=\"contentinfo\"]"].map { ["do": "hide", "selector": $0] }),
    ]
}
