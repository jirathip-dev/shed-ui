import ShedFFI
import SwiftUI

enum Spot: Hashable {
    case home
    case thread(String)
    case page(String)

    var isThread: Bool { if case .thread = self { true } else { false } }
}

struct RootView: View {
    @Environment(Model.self) private var model
    @Environment(\.horizontalSizeClass) private var width
    @State private var tab = Place.home
    @State private var path: [Spot] = []
    @State private var composing = false
    @State private var searching = false
    @State private var settings = false

    enum Place: Hashable { case home, threads, machines, new }

    var body: some View {
        Group {
            if width == .regular { sides } else { tabs }
        }
        .environment(\.way, Way(place: { open(.page($0)) }, thread: { open(.thread($0)) }))
        .sheet(isPresented: $composing) {
            NewThreadView { open($0) }.modifier(SheetTrouble())
        }
        .sheet(isPresented: $searching) {
            SearchView { open($0) }.modifier(SheetTrouble())
        }
        .sheet(isPresented: $settings) {
            SettingsView { open(.thread($0)) }.modifier(SheetTrouble())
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
        .onChange(of: width) { fold() }
        .onChange(of: model.given?.id, initial: true) { if model.given != nil { composing = true } }
        .onChange(of: model.wanted, initial: true) {
            guard let wanted = model.wanted else { return }
            model.wanted = nil
            open(.thread(wanted))
        }
    }

    private var tabs: some View {
        TabView(selection: Binding { tab } set: { if $0 == .new { composing = true } else { tab = $0 } }) {
            SwiftUI.Tab("Home", systemImage: "house", value: Place.home) {
                stack(.home) { HomeView(open: open) }
            }
            .badge(wrong)
            SwiftUI.Tab("Threads", systemImage: "bubble.left", value: Place.threads) {
                stack(.threads) { ThreadsView(open: open, compose: compose) }
            }
            SwiftUI.Tab("Machines", systemImage: "desktopcomputer", value: Place.machines) {
                stack(.machines) { PageView(place: "machines", root: "Machines") }
            }
            SwiftUI.Tab("New thread", systemImage: "square.and.pencil", value: Place.new, role: apart) { Tone.bg.ignoresSafeArea() }
        }
        .background {
            Button("New thread") { compose(nil) }.keyboardShortcut("n").opacity(0).accessibilityHidden(true)
        }
    }

    private var apart: TabRole {
        if #available(iOS 27, *) { .prominent } else { .search }
    }

    private var sides: some View {
        NavigationSplitView {
            ThreadsView(selected: path.last ?? .home, open: turn, compose: compose)
                .toolbar {
                    tools
                    ToolbarSpacer(placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) {
                        Button("New thread", systemImage: "square.and.pencil") { compose(nil) }.keyboardShortcut("n")
                    }
                }
        } detail: {
            NavigationStack(path: Binding { Array(path.dropFirst()) } set: { path = Array(path.prefix(1)) + $0 }) {
                screen(path.first ?? .home).navigationDestination(for: Spot.self) { screen($0) }
            }
            .id(path.first)
        }
    }

    private func stack(_ here: Place, @ViewBuilder _ root: () -> some View) -> some View {
        NavigationStack(path: Binding { tab == here ? path : [] } set: { if tab == here { path = $0 } }) {
            root()
                .toolbar { tools }
                .navigationDestination(for: Spot.self) { screen($0).toolbarVisibility(.hidden, for: .tabBar) }
        }
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        ToolbarItemGroup(placement: .topBarTrailing) {
            Button("Search", systemImage: "magnifyingglass") { searching = true }.keyboardShortcut("k")
            Button("Settings", systemImage: "slider.horizontal.3") { settings = true }.keyboardShortcut(",")
        }
    }

    @ViewBuilder private func screen(_ spot: Spot) -> some View {
        switch spot {
        case .home: HomeView(open: open)
        case let .thread(id): ThreadView(id: id) { path.removeAll { $0 == spot } }.id(id)
        case let .page(place): PageView(place: place).id(place)
        }
    }

    private var wrong: Int {
        guard let count = model.snapshot?.home?.count else { return 0 }
        return Int(tallyLed(count: count))
    }

    private func compose(_ project: String??) {
        if let project { model.place = .some(project) }
        composing = true
    }

    private func open(_ spot: Spot) {
        (composing, searching, settings) = (false, false, false)
        if spot == .home { return (tab, path) = (.home, []) }
        if spot.isThread, let at = path.firstIndex(where: \.isThread) { path.removeSubrange(at...) }
        if path.last != spot { path.append(spot) }
    }

    private func fold() {
        let machines = Spot.page("machines")
        if width == .regular {
            if tab == .machines { path.insert(machines, at: 0) }
        } else if path.first == machines {
            tab = .machines
            path.removeFirst()
        } else if tab == .machines {
            tab = path.first?.isThread == true ? .threads : .home
        }
    }

    private func turn(_ spot: Spot) {
        (tab, path) = (spot.isThread ? .threads : .home, spot == .home ? [] : [spot])
    }

    private func visit(_ url: URL) {
        if url.host() == "new" { return composing = true }
        if url.host() == "widget" { return model.push(from: url) }
        let known = model.snapshot?.threads.contains { $0.id == url.lastPathComponent } ?? true
        if known { model.wanted = url.lastPathComponent } else { model.notice = "That thread is gone" }
    }

    private func follow(_ url: URL) async {
        if case let .outcome(found)? = try? await model.attempt(.page(.find(link: url.absoluteString))), let place = found.place {
            open(.page(place))
        } else {
            await UIApplication.shared.open(url)
        }
    }
}
