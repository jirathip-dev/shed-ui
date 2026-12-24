import ShedFFI
import SwiftUI
import WebKit

struct SamePage: WebPage.NavigationDeciding {
    let open: (URLRequest) -> Void

    func decidePolicy(for action: WebPage.NavigationAction, preferences _: inout WebPage.NavigationPreferences) async -> WKNavigationActionPolicy {
        guard action.target == nil else { return .allow }
        open(action.request)
        return .cancel
    }
}

final class Leaf: Identifiable {
    private(set) var page = WebPage()
    private var detour: (here: String, there: String)?

    init() {
        page = WebPage(navigationDecider: SamePage { [weak self] in self?.page.load($0) })
        page.isInspectable = true
    }

    func load(_ asked: URL, by way: URL) {
        let origin = { (url: URL) in "http://\(url.host() ?? ""):\(url.port ?? 80)" }
        detour = asked.port == way.port ? nil : (origin(way), origin(asked))
        page.load(way)
    }

    func home(_ text: String) -> String {
        detour.map { text.replacing($0.here, with: $0.there) } ?? text
    }

    var address: String { home(page.url?.absoluteString ?? "") }

    var name: String {
        let host = page.url?.host() ?? "New page"
        return page.title.isEmpty ? host : page.title
    }
}

@Observable
final class Browser {
    var leaves: [Leaf] = []
    var shown: Leaf?

    func open(_ asked: URL, by way: URL) {
        let leaf = shown ?? Leaf()
        if shown == nil { leaves.append(leaf) }
        shown = leaf
        leaf.load(asked, by: way)
    }

    func close(_ leaf: Leaf) {
        leaves.removeAll { $0 === leaf }
        shown = leaves.last
    }
}

struct BrowserView: View {
    let thread: String
    let browser: Browser
    let attachments: Attachments
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var typed = ""
    @State private var ports: [Port] = []
    @State private var picking = false
    @State private var finding = false

    var body: some View {
        NavigationStack {
            Group {
                if let leaf = browser.shown {
                    WebView(leaf.page).findNavigator(isPresented: $finding).id(leaf.id)
                } else {
                    servers
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) { address }
            .background(Tone.bg)
            .navigationTitle("Browser")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                ToolbarItemGroup(placement: .topBarTrailing) {
                    pages
                    if let leaf = browser.shown { tools(leaf) }
                }
                if let leaf = browser.shown {
                    ToolbarItemGroup(placement: .bottomBar) { steps(leaf.page) }
                }
            }
        }
        .interactiveDismissDisabled()
        .task { await look() }
        .task(id: picking) { await wait() }
        .onChange(of: browser.shown?.page.url, initial: true) { typed = browser.shown?.address ?? "" }
    }

    private var address: some View {
        VStack(spacing: 0) {
            TextField("Address, port or search", text: $typed)
                .keyboardType(.webSearch)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .onSubmit { go(typed) }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Tone.message, in: .rect(cornerRadius: 10))
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
            if let page = browser.shown?.page, page.isLoading {
                ProgressView(value: page.estimatedProgress).progressViewStyle(.linear)
            }
        }
        .background(Tone.bg)
    }

    private var servers: some View {
        List {
            section("This thread's servers", ports.filter(\.here))
            section("Other servers", ports.filter { !$0.here })
            if ports.isEmpty {
                Text("No server is running on your Mac. Start one in the terminal, or type an address above.").foregroundStyle(Tone.muted)
            }
        }
        .refreshable { await look() }
    }

    @ViewBuilder private func section(_ name: String, _ ports: [Port]) -> some View {
        if !ports.isEmpty {
            Section(name) {
                ForEach(ports, id: \.port) { port in
                    Button { go(String(port.port)) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: "localhost:\(port.port)").foregroundStyle(Tone.fg)
                            Text("\(port.program) in \(port.folder)").font(.caption).foregroundStyle(Tone.muted)
                        }
                    }
                }
            }
        }
    }

    private var pages: some View {
        Menu("Pages", systemImage: "square.on.square") {
            ForEach(browser.leaves) { leaf in
                Button(leaf.name, systemImage: leaf === browser.shown ? "checkmark" : "globe") { browser.shown = leaf }
            }
            Button("New page", systemImage: "plus") {
                browser.shown = nil
                Task { await look() }
            }
            if let leaf = browser.shown {
                Button("Close page", systemImage: "xmark", role: .destructive) { browser.close(leaf) }
            }
        }
    }

    private func tools(_ leaf: Leaf) -> some View {
        Menu("Page", systemImage: "ellipsis") {
            Button("Point at an element", systemImage: "scope") {
                Task {
                    _ = try? await leaf.page.callJavaScript("return \(pickScript())")
                    picking = true
                }
            }
            Button("Attach a picture", systemImage: "photo") { Task { await picture(leaf.page) } }
            Button("Find on the page", systemImage: "magnifyingglass") { finding = true }
            if let link = safeLink(leaf.page.url?.absoluteString) {
                SwiftUI.Link(destination: link) { Label("Open in Safari", systemImage: "safari") }
            }
        }
    }

    @ViewBuilder private func steps(_ page: WebPage) -> some View {
        let (back, forward) = (page.backForwardList.backList.last, page.backForwardList.forwardList.first)
        Button("Back", systemImage: "chevron.left") { if let back { page.load(back) } }.disabled(back == nil)
        Button("Forward", systemImage: "chevron.right") { if let forward { page.load(forward) } }.disabled(forward == nil)
        Spacer()
        if picking { Button("Stop pointing") { picking = false } }
        Spacer()
        if page.isLoading {
            Button("Stop", systemImage: "xmark") { page.stopLoading() }
        } else {
            Button("Reload", systemImage: "arrow.clockwise") { page.reload() }
        }
    }

    private func look() async {
        if case let .ports(found)? = await model.ask(.browser(.ports(thread: thread))) { ports = found }
    }

    private func go(_ typed: String) {
        Task {
            if let (asked, way) = await model.address(typed) { browser.open(asked, by: way) }
        }
    }

    private func picture(_ page: WebPage) async {
        let data = try? await page.exported(as: .image())
        guard let png = data.flatMap(UIImage.init(data:))?.pngData() else {
            model.trouble = "The page gave no picture"
            return
        }
        await attachments.add(name: "Page.png", bytes: png, to: model)
        dismiss()
    }

    private func wait() async {
        while picking, !Task.isCancelled, let leaf = browser.shown {
            if let picked = try? await leaf.page.callJavaScript("return \(pickedScript())") as? String, !picked.isEmpty {
                let said = leaf.home(picked)
                let draft = model.drafts[thread] ?? ""
                model.drafts[thread] = draft.isEmpty ? said : "\(draft)\n\(said)"
                picking = false
                dismiss()
            }
            try? await Task.sleep(for: .milliseconds(200))
        }
    }
}
