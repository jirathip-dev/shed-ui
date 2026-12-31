import ShedFFI
import SwiftUI

enum Spot: Hashable {
    case thread(String)
    case page(String)

    static func of(_ thread: Thread) -> Self { thread.elsewhere.map { .page($0.page) } ?? .thread(thread.id) }

    var isThread: Bool { if case .thread = self { true } else { false } }
}

enum Errand: String, Identifiable {
    case compose, search, settings, project

    var id: String { rawValue }
}

struct RootView: View {
    @Environment(Model.self) private var model
    @Environment(\.horizontalSizeClass) private var width
    @AppStorage("lastThread") private var last = ""
    @State private var path: [Spot] = []
    @State private var errand: Errand?
    @State private var sought: String?

    var body: some View {
        Group {
            if width == .regular { sides } else { stack }
        }
        .background { shortcuts }
        .modifier(WarningBar { open(.page($0)) })
        .environment(\.way, Way(place: { open(.page($0)) }, thread: { open(.thread($0)) }))
        .sheet(item: $errand) { errand in
            Group {
                switch errand {
                case .compose: NewThreadView { open($0) }
                case .search: SearchView { open($0) }
                case .settings: SettingsView { open(.thread($0)) }
                case .project: AddProjectView { model.notice = "\($0.name) is added" }
                }
            }
            .modifier(SheetTrouble())
        }
        .environment(\.openURL, OpenURLAction { url in
            let link = url.absoluteString
            if let file = fileLink(link: link) {
                if model.current != nil { model.aimed = file }
                return .handled
            }
            if mayBeOurs(link: link) {
                Task { await follow(url) }
                return .handled
            }
            guard url.scheme == "shed-ui" else { return .systemAction }
            visit(url)
            return .handled
        })
        .onOpenURL(perform: visit)
        .onChange(of: width) { resume() }
        .onChange(of: model.snapshot?.threads.contains { $0.id == last }, initial: true) { resume() }
        .onChange(of: model.link) { if model.link == .online { seek() } }
        .onChange(of: model.given?.id, initial: true) { if model.given != nil { errand = .compose } }
        .onChange(of: model.wanted, initial: true) {
            guard let wanted = model.wanted else { return }
            model.wanted = nil
            open(.thread(wanted))
        }
        .onChange(of: path) { if case let .thread(id)? = path.last(where: \.isThread) { last = id } }
    }

    private var stack: some View {
        NavigationStack(path: $path) {
            ThreadsView(open: open, compose: compose) { errand = $0 }
                .navigationDestination(for: Spot.self) { screen($0) }
        }
    }

    private var sides: some View {
        NavigationSplitView {
            ThreadsView(side: true, selected: path.last, open: pick, compose: compose) { errand = $0 }
        } detail: {
            NavigationStack(path: Binding { Array(path.dropFirst()) } set: { path = Array(path.prefix(1)) + $0 }) {
                Group {
                    if let first = path.first { screen(first) } else { nothing }
                }
                .navigationDestination(for: Spot.self) { screen($0) }
            }
            .id(path.first)
        }
    }

    private var nothing: some View {
        ContentUnavailableView {
            Label("No thread is open", systemImage: "bubble.left")
        } actions: {
            Button("New thread") { errand = .compose }.buttonStyle(.bordered)
        }
        .background(Tone.bg)
    }

    private var shortcuts: some View {
        Group {
            Button("New thread") { errand = .compose }.keyboardShortcut("n")
            Button("Search") { errand = .search }.keyboardShortcut("k")
            Button("Settings") { errand = .settings }.keyboardShortcut(",")
        }
        .opacity(0)
        .accessibilityHidden(true)
    }

    @ViewBuilder private func screen(_ spot: Spot) -> some View {
        switch spot {
        case let .thread(id): ThreadView(id: id) { path.removeAll { $0 == spot } }.id(id)
        case let .page(place): PageView(place: place).id(place)
        }
    }

    private func compose(_ project: String??) {
        if let project { model.place = .some(project) }
        errand = .compose
    }

    private func open(_ spot: Spot) {
        if errand == .compose { model.fresh.stays = true }
        (errand, sought) = (nil, nil)
        if spot.isThread, let at = path.firstIndex(where: \.isThread) { path.removeSubrange(at...) }
        if path.last != spot { path.append(spot) }
    }

    private func pick(_ spot: Spot) {
        sought = nil
        path = [spot]
    }

    private func resume() {
        guard width == .regular, path.isEmpty, model.snapshot?.threads.contains(where: { $0.id == last }) == true else { return }
        path = [.thread(last)]
    }

    private func visit(_ url: URL) {
        if url.host() == "new" { return errand = .compose }
        if url.host() == "widget" { return }
        sought = url.lastPathComponent
        seek()
    }

    private func seek() {
        guard let id = sought else { return }
        if model.snapshot?.threads.contains(where: { $0.id == id }) == true {
            (sought, model.wanted) = (nil, id)
        } else if model.link == .online {
            (sought, model.notice) = (nil, "That thread is gone")
        } else {
            model.notice = "It opens when your computer can be reached"
        }
    }

    private func follow(_ url: URL) async {
        if case let .outcome(found)? = try? await model.attempt(.page(.find(link: url.absoluteString))), let place = found.place {
            open(.page(place))
        } else {
            await UIApplication.shared.open(url)
        }
    }
}
