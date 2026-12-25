import ShedFFI
import SwiftUI

@main
struct ShedUIApp: App {
    @UIApplicationDelegateAdaptor(Pushes.self) private var pushes
    @State private var model = Model()
    @AppStorage("look") private var look = Look.system
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Group {
                if model.service == nil {
                    PairView()
                } else {
                    HomeView()
                }
            }
            .modifier(TroubleAlert(level: 0))
            .modifier(NoticeBar())
            .environment(model)
            .tint(Tone.primary)
            .preferredColorScheme(look.scheme)
            .onChange(of: phase) {
                if phase == .active {
                    model.wake()
                    Pushes.follow()
                    Task {
                        await model.collect()
                        await model.tile()
                        await model.measure()
                    }
                }
                if phase == .background {
                    Alerts.plan()
                    model.keep()
                }
            }
        }
        .backgroundTask(.appRefresh(Alerts.look)) { await model.look() }
    }
}

struct NoticeBar: ViewModifier {
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.overlay(alignment: .top) {
            if let notice = model.notice {
                Text(notice)
                    .font(.footnote.weight(.medium))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(.regularMaterial, in: .capsule)
                    .padding(.top, 8)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .onTapGesture { model.notice = nil }
                    .task(id: notice) {
                        try? await Task.sleep(for: .seconds(4))
                        if !Task.isCancelled { model.notice = nil }
                    }
            }
        }
        .animation(.snappy, value: model.notice)
    }
}

struct TroubleAlert: ViewModifier {
    let level: Int
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.alert("That did not work", isPresented: failed) {
            Button("OK") { model.trouble = nil }
        } message: {
            Text(model.trouble ?? "")
        }
    }

    private var failed: Binding<Bool> {
        Binding { model.trouble != nil && level == model.sheets } set: { if !$0 { model.trouble = nil } }
    }
}

struct SheetTrouble: ViewModifier {
    @Environment(Model.self) private var model
    @State private var level = -1

    func body(content: Content) -> some View {
        content
            .modifier(TroubleAlert(level: level))
            .modifier(NoticeBar())
            .onAppear {
                model.sheets += 1
                level = model.sheets
            }
            .onDisappear { model.sheets -= 1 }
    }
}

enum Spot: Hashable {
    case thread(String)
    case page(String)
}

struct HomeView: View {
    @Environment(Model.self) private var model
    @State private var selected: Spot?
    @State private var composing = false

    var body: some View {
        NavigationSplitView {
            ThreadsView(selected: $selected, composing: $composing)
        } detail: {
            switch selected {
            case let .thread(id): ThreadView(id: id) { selected = nil }.id(id)
            case let .page(place): PageStack(place: place) { selected = .thread($0) }.id(place)
            case nil: ContentUnavailableView("No thread open", systemImage: "bubble.left.and.text.bubble.right")
            }
        }
        .sheet(isPresented: $composing) {
            NewThreadView { selected = $0 }.modifier(SheetTrouble())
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
        .onChange(of: model.given?.id, initial: true) { if model.given != nil { composing = true } }
        .onChange(of: model.wanted, initial: true) {
            guard let wanted = model.wanted else { return }
            (model.wanted, composing, selected) = (nil, false, .thread(wanted))
        }
    }

    private func visit(_ url: URL) {
        if url.host() == "new" { return composing = true }
        if url.host() == "widget" { return model.push(from: url) }
        let known = model.snapshot?.threads.contains { $0.id == url.lastPathComponent } ?? true
        if known { model.wanted = url.lastPathComponent } else { model.notice = "That thread is gone" }
    }

    private func follow(_ url: URL) async {
        if case let .outcome(found)? = try? await model.attempt(.page(.find(link: url.absoluteString))), let place = found.place {
            (composing, selected) = (false, .page(place))
        } else {
            await UIApplication.shared.open(url)
        }
    }
}
