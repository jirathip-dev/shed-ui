import ShedFFI
import SwiftUI

struct ThreadsView: View {
    var selected: Spot?
    let open: (Spot) -> Void
    let compose: (String??) -> Void
    @Environment(Model.self) private var model
    @AppStorage("byProject") private var byProject = false
    @State private var settledOpen = false
    @State private var snoozedOpen = false
    @State private var held = Held()

    private var threads: [Thread] { model.snapshot?.threads ?? [] }

    var body: some View {
        let kept = model.waiting.filter { letter in !threads.contains { $0.id == letter.thread } }
        List {
            if model.link != .online { LinkRow() }
            if let selected {
                Section {
                    place(.home, "Home", "house", on: selected)
                    place(.page("machines"), "Machines", "desktopcomputer", on: selected)
                }
            }
            if !kept.isEmpty {
                Section("Waiting for your computer") { ForEach(kept, id: \.id) { LetterRow(letter: $0) } }
            }
            Section {
                rows(byProject ? model.sections.open.filter(\.pinned) : model.sections.open)
                if threads.isEmpty { Text("No threads yet").foregroundStyle(Tone.muted) }
            } header: {
                heading
            }
            if byProject {
                ForEach(projectFolders(sections: model.sections, projects: model.snapshot?.projects ?? []), id: \.project) { folder in
                    FolderSection(folder: folder, start: { compose(.some($0)) }) { rows($0, grouped: false) }
                }
            }
            if !byProject, !model.sections.working.isEmpty {
                Section("Working") { rows(model.sections.working) }
            }
            if !model.sections.snoozed.isEmpty {
                Section("Snoozed", isExpanded: $snoozedOpen) { rows(model.sections.snoozed) }
            }
            if !model.sections.settled.isEmpty {
                Section("Settled", isExpanded: $settledOpen) { rows(model.sections.settled) }
            }
        }
        .listStyle(.sidebar)
        .modifier(Graphite())
        .safeAreaInset(edge: .bottom) { StrainPill { open(.page("diagnostics")) } }
        .refreshable { model.wake() }
        .navigationTitle("Threads")
        .toolbarTitleDisplayMode(.inlineLarge)
        .modifier(HeldDialogs(held: $held))
    }

    private var heading: some View {
        HStack {
            Text(model.project.flatMap { id in model.snapshot?.projects.first { $0.id == id }?.name } ?? "All projects")
            Spacer()
            Menu("Arrange", systemImage: "line.3.horizontal.decrease") {
                Picker("Project", selection: Binding { model.project } set: { model.project = $0 }) {
                    Text("All projects").tag(String?.none)
                    ForEach(model.snapshot?.projects.filter { !$0.archived } ?? [], id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                }
                Toggle("Group by project", systemImage: "folder", isOn: $byProject)
            }
            .labelStyle(Reachable())
        }
    }

    @ViewBuilder private func ground(on: Bool) -> some View {
        if selected == nil {
            Tone.card
        } else {
            RoundedRectangle(cornerRadius: 14).fill(on ? Tone.message : Color.clear)
        }
    }

    private func place(_ spot: Spot, _ name: String, _ symbol: String, on selected: Spot) -> some View {
        Button { open(spot) } label: {
            Label(name, systemImage: symbol).frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect)
        }
        .foregroundStyle(Tone.fg)
        .listRowBackground(ground(on: selected == spot))
        .accessibilityAddTraits(selected == spot ? .isSelected : [])
    }

    private func rows(_ threads: [Thread], grouped: Bool = true) -> some View {
        GroupedRows(threads: threads, grouped: grouped) { thread in
            let on = selected == .thread(thread.id)
            Button { open(.thread(thread.id)) } label: { ThreadRow(thread: thread, project: model.project(of: thread)) }
                .listRowBackground(ground(on: on))
                .listRowInsets(EdgeInsets(top: 9, leading: 14, bottom: 9, trailing: 14))
                .accessibilityAddTraits(on ? .isSelected : [])
                .swipeActions(edge: .trailing) {
                    Button("Delete", systemImage: "trash", role: .destructive) { held.deleting = thread }
                    Button(thread.settled ? "Reopen" : "Settle", systemImage: "checkmark") {
                        model.later(.thread(.settle(thread: thread.id, settled: !thread.settled)))
                    }
                    .tint(Tone.ok)
                }
                .swipeActions(edge: .leading) {
                    Button(thread.pinned ? "Unpin" : "Pin", systemImage: thread.pinned ? "pin.slash" : "pin") {
                        model.tell(.thread(.pin(thread: thread.id, pinned: !thread.pinned)))
                    }
                    .tint(Tone.info)
                }
                .modifier(Holding(thread: thread, held: $held))
        }
    }
}

struct Held {
    var renaming: Thread?
    var deleting: Thread?
    var grouping: Thread?
    var napping: Thread?
    var using: Thread?
    var sharing: Shown?
}

struct Holding: ViewModifier {
    let thread: Thread
    @Binding var held: Held
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.contextMenu {
            ThreadMenu(
                thread: thread, rename: { held.renaming = thread }, delete: { held.deleting = thread }, group: { held.grouping = thread },
                nap: { held.napping = thread }, use: { held.using = thread }, open: { held.sharing = Shown(place: $0) }
            )
        } preview: {
            ThreadDetails(thread: thread, project: model.project(of: thread), machine: model.snapshot?.host ?? "")
        }
    }
}

struct HeldDialogs: ViewModifier {
    @Binding var held: Held

    func body(content: Content) -> some View {
        content
            .sheet(item: $held.sharing) { shown in
                PullSheet(place: shown.place) { held.sharing = nil }.modifier(SheetTrouble())
            }
            .modifier(ThreadDialogs(
                renaming: $held.renaming, deleting: $held.deleting, grouping: $held.grouping, napping: $held.napping, using: $held.using
            ))
    }
}

struct ThreadDialogs: ViewModifier {
    @Binding var renaming: Thread?
    @Binding var deleting: Thread?
    @Binding var grouping: Thread?
    @Binding var napping: Thread?
    @Binding var using: Thread?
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
            .sheet(isPresented: Binding { using != nil } set: { if !$0 { using = nil } }) {
                if let using { UseView(thread: using).modifier(SheetTrouble()) }
            }
    }

    private func delete(_ thread: Thread, tree: Bool) {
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
    let use: () -> Void
    let open: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.openURL) private var openURL

    var body: some View {
        ControlGroup {
            Button("Fork", systemImage: "arrow.triangle.branch") { Task { await model.fork(thread.id, at: nil) } }
            Button("Copy link", systemImage: "link") { UIPasteboard.general.string = threadLink(thread: thread) }
        }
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
        Button("Use in…", systemImage: "text.append", action: use)
        GroupMenu(thread: thread, create: group)
        HomeMenu(thread: thread)
        let pulls = threadPulls(thread: thread)
        if !pulls.isEmpty {
            Menu("Pull requests", systemImage: "arrow.triangle.pull") {
                ForEach(pulls, id: \.link) { pull in
                    Button([pull.name, pull.title, pull.state ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")) {
                        if let place = pull.place { open(place) } else if let link = safeLink(pull.link) { openURL(link) }
                    }
                }
            }
        }
        Button("Archive", systemImage: "archivebox") { model.tell(.thread(.archive(thread: thread.id, archived: true))) }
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
    case "merged": Tone.review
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
            Button { model.wake() } label: { Label("Your computer cannot be reached. Try again", systemImage: "wifi.slash") }
                .foregroundStyle(Tone.bad)
        case .unpaired:
            Button { model.disconnect() } label: { Label("This device is no longer paired. Pair again", systemImage: "lock") }
                .foregroundStyle(Tone.bad)
        }
    }
}

enum Elapsed {
    static func since(_ start: UInt64?) -> String {
        let (end, start) = (now(), start ?? now())
        return duration(secs: end > start ? end - start : 0)
    }
}
