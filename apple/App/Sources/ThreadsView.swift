import ShedFFI
import SwiftUI

struct ThreadsView: View {
    @Environment(Model.self) private var model
    @Binding var selected: Spot?
    @Binding var composing: Bool
    @State private var settings = false
    @State private var settledOpen = false
    @State private var snoozedOpen = false
    @State private var renaming: Thread?
    @State private var deleting: Thread?

    var body: some View {
        @Bindable var model = model
        List(selection: $selected) {
            if model.link != .online {
                LinkRow()
            }
            if model.query.isEmpty {
                Section {
                    ForEach(stops(settings: false), id: \.place) { stop in
                        NavigationLink(value: Spot.page(stop.place)) { Label(stop.name, systemImage: stop.glyph.symbol ?? "circle") }
                    }
                }
            }
            Section("Threads") {
                rows(model.sections.open)
                if model.snapshot?.threads.isEmpty == true {
                    Text("No threads yet").foregroundStyle(Tone.muted)
                }
            }
            if !model.sections.working.isEmpty {
                Section("Working") { rows(model.sections.working) }
            }
            if !model.sections.snoozed.isEmpty {
                Section(isExpanded: $snoozedOpen) {
                    rows(model.sections.snoozed)
                } header: {
                    Text("Snoozed")
                }
            }
            if !model.sections.settled.isEmpty {
                Section(isExpanded: $settledOpen) {
                    rows(model.sections.settled)
                } header: {
                    Text("Settled")
                }
            }
        }
        .listStyle(.sidebar)
        .searchable(text: $model.query, prompt: "Search threads")
        .refreshable { model.wake() }
        .navigationTitle(model.snapshot?.host ?? model.service?.host ?? "shed-ui")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button("Settings", systemImage: "gearshape") { settings = true }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu("Filter", systemImage: "line.3.horizontal.decrease") {
                    Picker("Project", selection: $model.project) {
                        Text("All projects").tag(String?.none)
                        ForEach(model.snapshot?.projects ?? [], id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                    }
                }
            }
            ToolbarSpacer(placement: .bottomBar)
            ToolbarItem(placement: .bottomBar) {
                Button("New thread", systemImage: "square.and.pencil") { composing = true }.keyboardShortcut("n")
            }
        }
        .sheet(isPresented: $settings) {
            SettingsView { selected = .thread($0) }.modifier(SheetTrouble())
        }
        .modifier(ThreadDialogs(renaming: $renaming, deleting: $deleting) { if selected == .thread($0) { selected = nil } })
    }

    private func rows(_ threads: [Thread]) -> some View {
        ForEach(threads, id: \.id) { thread in
            NavigationLink(value: Spot.thread(thread.id)) { ThreadRow(thread: thread, project: model.project(of: thread)) }
                .swipeActions(edge: .trailing) {
                    Button("Delete", systemImage: "trash", role: .destructive) { deleting = thread }
                    Button(thread.settled ? "Reopen" : "Settle", systemImage: "checkmark") {
                        model.tell(.thread(.settle(thread: thread.id, settled: !thread.settled)))
                    }
                    .tint(Tone.ok)
                }
                .swipeActions(edge: .leading) {
                    Button(thread.pinned ? "Unpin" : "Pin", systemImage: thread.pinned ? "pin.slash" : "pin") {
                        model.tell(.thread(.pin(thread: thread.id, pinned: !thread.pinned)))
                    }
                    .tint(Tone.primary)
                }
                .contextMenu {
                    ThreadMenu(thread: thread, rename: { renaming = thread }, delete: { deleting = thread })
                }
        }
    }
}

struct ThreadDialogs: ViewModifier {
    @Binding var renaming: Thread?
    @Binding var deleting: Thread?
    var gone: (String) -> Void = { _ in }
    @Environment(Model.self) private var model
    @State private var title = ""

    func body(content: Content) -> some View {
        content
            .onChange(of: renaming?.id) { title = renaming?.title ?? title }
            .alert("Rename thread", isPresented: Binding { renaming != nil } set: { if !$0 { renaming = nil } }, presenting: renaming) { thread in
                TextField("Title", text: $title)
                Button("Cancel", role: .cancel) {}
                Button("Rename") { model.tell(.thread(.rename(thread: thread.id, title: title))) }
            }
            .confirmationDialog(
                "Delete this thread?",
                isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } },
                titleVisibility: .visible,
                presenting: deleting
            ) { thread in
                Button("Delete thread", role: .destructive) { delete(thread, tree: false) }
                if thread.worktree {
                    Button("Delete thread and its worktree", role: .destructive) { delete(thread, tree: true) }
                }
            } message: { thread in
                Text(thread.worktree ? "Deleting the worktree loses work that is not committed." : thread.title)
            }
    }

    private func delete(_ thread: Thread, tree: Bool) {
        gone(thread.id)
        model.tell(.thread(.delete(thread: thread.id, removeWorktree: tree)))
    }
}

struct ThreadMenu: View {
    let thread: Thread
    let rename: () -> Void
    let delete: () -> Void
    @Environment(Model.self) private var model

    var body: some View {
        Button(thread.pinned ? "Unpin" : "Pin", systemImage: thread.pinned ? "pin.slash" : "pin") {
            model.tell(.thread(.pin(thread: thread.id, pinned: !thread.pinned)))
        }
        Button(thread.settled ? "Bring back" : "Settle", systemImage: "checkmark") {
            model.tell(.thread(.settle(thread: thread.id, settled: !thread.settled)))
        }
        if thread.snoozed != nil {
            Button("Wake now", systemImage: "sun.max") { model.tell(.thread(.snooze(thread: thread.id, until: nil))) }
        } else {
            Menu("Snooze", systemImage: "moon") {
                ForEach([("An hour", 1), ("A day", 24), ("A week", 168)], id: \.0) { name, hours in
                    Button(name) { model.tell(.thread(.snooze(thread: thread.id, until: now() + UInt64(hours) * 3600))) }
                }
            }
        }
        Button("Archive", systemImage: "archivebox") { model.tell(.thread(.archive(thread: thread.id, archived: true))) }
        Button("Copy link", systemImage: "link") { UIPasteboard.general.string = threadLink(thread: thread) }
        Button("Rename", systemImage: "pencil", action: rename)
        Divider()
        Button("Delete", systemImage: "trash", role: .destructive, action: delete)
    }
}

func pullColor(_ state: String?) -> Color {
    switch state?.lowercased() {
    case "open": Tone.ok
    case "merged": Tone.keyword
    case "closed": Tone.bad
    default: Tone.faint
    }
}

struct LinkRow: View {
    @Environment(Model.self) private var model

    var body: some View {
        switch model.link {
        case .online: EmptyView()
        case .connecting: Label("Connecting…", systemImage: "wifi").foregroundStyle(Tone.muted)
        case .offline:
            Button { model.wake() } label: { Label("Your Mac cannot be reached. Try again", systemImage: "wifi.slash") }
                .foregroundStyle(Tone.warn)
        case .unpaired:
            Button { model.disconnect() } label: { Label("This device is no longer paired. Pair again", systemImage: "lock") }
                .foregroundStyle(Tone.bad)
        }
    }
}

struct ThreadRow: View {
    let thread: Thread
    let project: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Badge(name: project)
                Text(project).inRow(Tone.muted).lineLimit(1)
                if thread.pinned {
                    Image(systemName: "pin.fill").imageScale(.small).inRow(Tone.faint)
                }
                Spacer()
                StatusLabel(thread: thread)
            }
            .font(.caption)
            Text(thread.title).font(.subheadline.weight(.medium)).lineLimit(1)
            HStack(spacing: 5) {
                Image(systemName: "arrow.triangle.branch").imageScale(.small)
                Text(thread.branch ?? "No branch").lineLimit(1).truncationMode(.middle)
                Spacer()
                if let state = thread.pullState {
                    Image(systemName: "arrow.triangle.pull").inRow(pullColor(state)).accessibilityLabel("Pull request \(state)")
                }
                Text(agentName(id: thread.agent))
            }
            .font(.caption)
            .inRow(Tone.faint)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }
}

struct StatusLabel: View {
    let thread: Thread

    var body: some View {
        switch thread.status {
        case .approval: Text("Approval").inRow(Tone.warn)
        case .starting: Text("Starting").inRow(Tone.info)
        case .working:
            TimelineView(.periodic(from: .now, by: 1)) { _ in
                Text("Working \(Elapsed.since(thread.workingSince))").inRow(Tone.info).monospacedDigit()
            }
        case .failed: Text("Failed").inRow(Tone.bad)
        case .idle:
            if thread.unread {
                Label("Done", systemImage: "checkmark").inRow(Tone.ok)
            } else {
                Text(ago(now: now(), then: thread.updated)).inRow(Tone.faint)
            }
        }
    }
}

struct InRow: ViewModifier {
    let color: Color
    @Environment(\.backgroundProminence) private var prominence

    func body(content: Content) -> some View {
        content.foregroundStyle(prominence == .increased ? Color.white : color)
    }
}

extension View {
    func inRow(_ color: Color) -> some View { modifier(InRow(color: color)) }
}

enum Elapsed {
    static func since(_ start: UInt64?) -> String {
        let (end, start) = (now(), start ?? now())
        return duration(secs: end > start ? end - start : 0)
    }
}
