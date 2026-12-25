import ShedFFI
import SwiftUI

struct ThreadsView: View {
    @Environment(Model.self) private var model
    @Binding var selected: Spot?
    @Binding var composing: Bool
    @AppStorage("byProject") private var byProject = false
    @State private var settings = false
    @State private var settledOpen = false
    @State private var snoozedOpen = false
    @State private var renaming: Thread?
    @State private var deleting: Thread?
    @State private var grouping: Thread?
    @State private var sharing: Shown?
    @State private var napping: Thread?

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
            let kept = model.waiting.filter { letter in !(model.snapshot?.threads.contains { $0.id == letter.thread } ?? false) }
            if !kept.isEmpty {
                Section("Waiting for your computer") { ForEach(kept, id: \.id) { LetterRow(letter: $0) } }
            }
            Section("Threads") {
                rows(byProject ? model.sections.open.filter(\.pinned) : model.sections.open)
                if model.snapshot?.threads.isEmpty == true {
                    Text("No threads yet").foregroundStyle(Tone.muted)
                }
            }
            if !model.query.isEmpty, !model.hits.isEmpty {
                Section("In messages") {
                    ForEach(model.hits, id: \.thread) { hit in
                        Button {
                            model.goal = hit.item
                            selected = .thread(hit.thread)
                        } label: {
                            HitRow(hit: hit)
                        }
                    }
                }
            }
            if byProject {
                ForEach(projectFolders(sections: model.sections, projects: model.snapshot?.projects ?? []), id: \.project) { folder in
                    FolderSection(folder: folder, start: start) { rows($0, grouped: false) }
                }
            }
            if !byProject, !model.sections.working.isEmpty {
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
        .safeAreaInset(edge: .bottom) { StrainPill { selected = .page("diagnostics") } }
        .task(id: model.query) { await model.seek() }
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
                        ForEach(model.snapshot?.projects.filter { !$0.archived } ?? [], id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                    }
                    Toggle("Group by project", systemImage: "folder", isOn: $byProject)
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
        .sheet(item: $sharing) { shown in
            PullSheet(place: shown.place) { sharing = nil }.modifier(SheetTrouble())
        }
        .modifier(ThreadDialogs(renaming: $renaming, deleting: $deleting, grouping: $grouping, napping: $napping) { if selected == .thread($0) { selected = nil } })
    }

    private func start(_ project: String?) {
        model.place = .some(project)
        composing = true
    }

    private func rows(_ threads: [Thread], grouped: Bool = true) -> some View {
        GroupedRows(threads: threads, grouped: grouped) { thread in
            NavigationLink(value: Spot.thread(thread.id)) { ThreadRow(thread: thread, project: model.project(of: thread)) }
                .swipeActions(edge: .trailing) {
                    Button("Delete", systemImage: "trash", role: .destructive) { deleting = thread }
                    Button(thread.settled ? "Reopen" : "Settle", systemImage: "checkmark") {
                        model.later(.thread(.settle(thread: thread.id, settled: !thread.settled)))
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
                    ThreadMenu(thread: thread, rename: { renaming = thread }, delete: { deleting = thread }, group: { grouping = thread }, nap: { napping = thread }, open: { sharing = Shown(place: $0) })
                }
        }
    }
}

struct ThreadDialogs: ViewModifier {
    @Binding var renaming: Thread?
    @Binding var deleting: Thread?
    @Binding var grouping: Thread?
    @Binding var napping: Thread?
    var gone: (String) -> Void = { _ in }
    @Environment(Model.self) private var model
    @State private var title = ""
    @State private var group = ""
    @State private var wake = ""

    func body(content: Content) -> some View {
        content
            .onChange(of: renaming?.id) { title = renaming?.title ?? title }
            .alert("Rename thread", isPresented: Binding { renaming != nil } set: { if !$0 { renaming = nil } }, presenting: renaming) { thread in
                TextField("Title", text: $title)
                Button("Cancel", role: .cancel) {}
                Button("Rename") { model.tell(.thread(.rename(thread: thread.id, title: title))) }
            }
            .alert("New group", isPresented: Binding { grouping != nil } set: { if !$0 { grouping = nil } }, presenting: grouping) { thread in
                TextField("Name", text: $group)
                Button("Cancel", role: .cancel) { group = "" }
                Button("Create") {
                    model.tell(.shelf(.join(threads: [thread.id], group: group)))
                    group = ""
                }
            }
            .alert("Snooze until", isPresented: Binding { napping != nil } set: { if !$0 { napping = nil } }, presenting: napping) { thread in
                TextField("tomorrow 9:00", text: $wake)
                Button("Cancel", role: .cancel) { wake = "" }
                Button("Snooze") {
                    model.later(.thread(.snoozeTill(thread: thread.id, when: wake)))
                    wake = ""
                }
                .disabled(wake.isEmpty)
            } message: { _ in
                Text("Such as 3 hours, 17:30 or friday")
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

struct Shown: Identifiable {
    let place: String
    var id: String { place }
}

struct ThreadMenu: View {
    let thread: Thread
    let rename: () -> Void
    let delete: () -> Void
    let group: () -> Void
    let nap: () -> Void
    let open: (String) -> Void
    @Environment(Model.self) private var model

    var body: some View {
        Button(thread.pinned ? "Unpin" : "Pin", systemImage: thread.pinned ? "pin.slash" : "pin") {
            model.tell(.thread(.pin(thread: thread.id, pinned: !thread.pinned)))
        }
        Button(thread.settled ? "Bring back" : "Settle", systemImage: "checkmark") {
            model.later(.thread(.settle(thread: thread.id, settled: !thread.settled)))
        }
        if thread.snoozed != nil {
            Button("Wake now", systemImage: "sun.max") { model.later(.thread(.snooze(thread: thread.id, until: nil))) }
        } else {
            Menu("Snooze", systemImage: "moon") {
                ForEach([("An hour", 1), ("A day", 24), ("A week", 168)], id: \.0) { name, hours in
                    Button(name) { model.later(.thread(.snooze(thread: thread.id, until: now() + UInt64(hours) * 3600))) }
                }
                Button("Until…", action: nap)
                Button("Until I wake it") { model.later(.thread(.snoozeTill(thread: thread.id, when: ""))) }
            }
        }
        if !thread.unread, !thread.settled, model.conversation?.thread.id != thread.id {
            Button("Mark as unread", systemImage: "envelope.badge") { model.tell(.thread(.unread(thread: thread.id))) }
        }
        GroupMenu(thread: thread, create: group)
        HomeMenu(thread: thread)
        Button("Archive", systemImage: "archivebox") { model.tell(.thread(.archive(thread: thread.id, archived: true))) }
        Button("Copy link", systemImage: "link") { UIPasteboard.general.string = threadLink(thread: thread) }
        Button("Share with a guest", systemImage: "person.badge.plus") { open("guest/\(thread.id)") }
        Button("Continue on another computer", systemImage: "desktopcomputer.and.arrow.down") { open("move/\(thread.id)") }
        Button("Rename", systemImage: "pencil", action: rename)
        Button("Write a new title", systemImage: "sparkles") { model.tell(.thread(.retitle(thread: thread.id))) }
        Divider()
        Button("Delete", systemImage: "trash", role: .destructive, action: delete)
    }
}

struct HomeMenu: View {
    let thread: Thread
    @Environment(Model.self) private var model

    private var busy: Bool { [Status.starting, .working, .approval].contains(thread.status) }

    var body: some View {
        if !busy {
            Menu("Move to project", systemImage: "arrow.right") {
                Section("The files stay where they are") {
                    ForEach((model.snapshot?.projects ?? []).filter { $0.path != thread.cwd && !$0.archived }, id: \.id) { project in
                        Button(project.name) { move(project.id) }
                    }
                    Button("A new folder, without a project") { move(nil) }
                }
            }
        }
        if thread.project == nil, !thread.worktree {
            Button("Turn into project", systemImage: "folder.badge.plus") { model.tell(.project(.add(path: thread.cwd))) }
        }
    }

    private func move(_ project: String?) {
        model.tell(.thread(.relocate(thread: thread.id, project: project)))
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

struct HitRow: View {
    let hit: Hit
    @Environment(Model.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(model.snapshot?.threads.first { $0.id == hit.thread }?.title ?? "").font(.subheadline.weight(.medium)).lineLimit(1)
            Text(hit.text).font(.caption).foregroundStyle(Tone.muted).lineLimit(3)
        }
        .foregroundStyle(Tone.fg)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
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
    @Environment(Model.self) private var model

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
                if let branch = thread.branch {
                    Image(systemName: "arrow.triangle.branch").imageScale(.small)
                    Text(branch).lineLimit(1).truncationMode(.middle)
                }
                Spacer()
                if let state = thread.pullState {
                    Image(systemName: "arrow.triangle.pull").inRow(pullColor(state)).accessibilityLabel("Pull request \(state)")
                }
                Text(worker(thread: thread, agents: model.snapshot?.agents ?? []))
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
        case _ where thread.guest ?? 0 > 0: Text("Request").inRow(Tone.warn)
        case .starting: Text("Starting").inRow(Tone.info)
        case .working:
            TimelineView(.periodic(from: .now, by: 1)) { _ in
                Text("Working \(Elapsed.since(thread.workingSince))").inRow(Tone.info).monospacedDigit()
            }
        case .failed: Text("Failed").inRow(Tone.bad)
        case .idle:
            if thread.limit != nil {
                Text("Limited").inRow(Tone.warn)
            } else if thread.unread {
                Label("Done", systemImage: "checkmark").inRow(Tone.ok)
            } else if thread.watched {
                Label("Watching", systemImage: "eye").inRow(Tone.info)
            } else if thread.guest != nil {
                Label("Shared", systemImage: "person").inRow(Tone.info)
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
