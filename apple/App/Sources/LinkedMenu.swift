import ShedFFI
import SwiftUI

struct LinkedMenu: View {
    let thread: Thread
    let add: () -> Void
    @Environment(Model.self) private var model
    @Environment(\.openURL) private var openURL

    var body: some View {
        Menu("Links", systemImage: "link") {
            ForEach(thread.linked.filter { $0.kind != .pull }, id: \.link) { item in
                Menu(linkedName(item: item), systemImage: glyph(item.kind)) {
                    if let state = item.state { Text(state.capitalized) }
                    if let link = safeLink(item.link) {
                        Button("Open", systemImage: "arrow.up.right") { openURL(link) }
                    }
                    Button("Remove this link", systemImage: "xmark", role: .destructive) {
                        model.tell(.git(.unlink(thread: thread.id, link: item.link)))
                    }
                }
            }
            Button("Link a pull request or issue", systemImage: "plus", action: add)
        }
    }

    private func glyph(_ kind: Tie) -> String {
        switch kind {
        case .pull: "arrow.triangle.pull"
        case .issue: "smallcircle.filled.circle"
        case .site: "globe"
        }
    }
}

struct LinkDialog: ViewModifier {
    let thread: String
    @Binding var shown: Bool
    @Environment(Model.self) private var model
    @State private var item = ""

    func body(content: Content) -> some View {
        content.alert("Link to this thread", isPresented: $shown) {
            TextField("#12 or a web address", text: $item)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            Button("Cancel", role: .cancel) { item = "" }
            Button("Link") {
                model.tell(.git(.link(thread: thread, item: item)))
                item = ""
            }
        }
    }
}
