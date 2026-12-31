import ShedFFI
import SwiftUI

struct MoreThreads: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.caption)
            .foregroundStyle(Tone.muted)
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
            .listRowBackground(Color.clear)
    }
}

struct ThreadsView: View {
    var side = false
    var selected: Spot?
    let open: (Spot) -> Void
    let compose: (String??) -> Void
    let run: (Errand) -> Void
    @Environment(Model.self) private var model
    @AppStorage("turnedParts") private var turned = ""
    @State private var held = Held()
    @State private var chosen: Set<String>?

    private var threads: [Thread] { model.snapshot?.threads ?? [] }
    private var groups: [ListPart] { model.parts.filter { $0.kind == .group } }

    var body: some View {
        let kept = model.waiting.filter { letter in !threads.contains { $0.id == letter.thread } }
        List {
            if model.snapshot != nil, [.offline, .unpaired].contains(model.link) { AwayRow() }
            if !kept.isEmpty {
                Section("Waiting for your computer") { ForEach(kept, id: \.id) { LetterRow(letter: $0) } }
            }
            if let steps = model.steps { FirstStepsView(steps: steps, go: begin) { open(.page($0)) } }
            if let only = model.computers.all.first(where: { $0.id == model.only }) {
                filter(only.name, "Shows all computers again") { model.only = nil }
            }
            if let only = model.choices.first(where: { $0.id == model.project }) {
                filter(only.name, "Shows all projects again") { model.project = nil }
            }
            ForEach(model.parts.filter { $0.kind != .group || $0.name == groups.first?.name }, id: \.key) { part in
                switch part.kind {
                case .group: Section(listHeading(kind: .group)) { ForEach(groups, id: \.key, content: group) }
                case .project:
                    Section(isExpanded: shown(part)) { rows(part) } header: {
                        ProjectHeading(part: part, open: shown(part).wrappedValue) { compose(.some($0)) }
                    }
                case .quiet, .snoozed, .settled:
                    Section("\(part.name) \(part.count)", isExpanded: shown(part)) { rows(part) }
                case .control: Section { rows(part) }
                default:
                    Section { rows(part) } header: {
                        HStack {
                            Text(part.name)
                            Spacer()
                            Text("\(part.count)").monospacedDigit()
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            if let text = model.moreThreads { MoreThreads(text: text) }
        }
        .listStyle(.sidebar)
        .modifier(Graphite())
        .contentMargins(.bottom, side ? 0 : 84, for: .scrollContent)
        .overlay { empty }
        .overlay(alignment: .bottomTrailing) { if !side, chosen == nil { pen } }
        .safeAreaInset(edge: .bottom) { if let chosen { bar(chosen) } }
        .refreshable { model.wake() }
        .navigationTitle("Threads")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(removing: .title)
        .toolbar { tools }
        .modifier(HeldDialogs(held: $held))
    }

    @ViewBuilder private var empty: some View {
        if model.snapshot == nil {
            Unreached()
        } else if threads.isEmpty, model.parts.isEmpty, model.moreThreads == nil, model.steps == nil, model.link == .online {
            ContentUnavailableView("No threads yet", systemImage: "bubble.left", description: Text("Start one with the button for a new thread."))
        }
    }

    private func filter(_ name: String, _ hint: String, clear: @escaping () -> Void) -> some View {
        Button(action: clear) {
            HStack {
                Text("Only \(name)").foregroundStyle(Tone.fg)
                Spacer()
                Image(systemName: "xmark.circle.fill").foregroundStyle(Tone.muted)
            }
            .font(.subheadline)
        }
        .accessibilityHint(hint)
    }

    private var pen: some View {
        Button { compose(nil) } label: {
            Image(systemName: "square.and.pencil")
                .font(.system(size: 21, weight: .medium))
                .foregroundStyle(Tone.onPrimary)
                .frame(width: 60, height: 60)
                .background(Tone.primary, in: .circle)
                .shadow(color: Tone.shade, radius: 10, y: 5)
        }
        .buttonStyle(.plain)
        .padding(.trailing, 18)
        .padding(.bottom, 6)
        .accessibilityLabel("New thread")
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) { ComputersMark(open: open) }.sharedBackgroundVisibility(.hidden)
        ToolbarItemGroup(placement: .topBarTrailing) {
            Button("Search", systemImage: "magnifyingglass") { run(.search) }
            menu
        }
        if side {
            ToolbarSpacer(placement: .bottomBar)
            ToolbarItem(placement: .bottomBar) { Button("New thread", systemImage: "square.and.pencil") { compose(nil) } }
        }
    }

    private var menu: some View {
        @Bindable var model = model
        return Menu("Menu", systemImage: "ellipsis") {
            Section {
                Picker("Sort the list", systemImage: "arrow.up.arrow.down", selection: $model.order) {
                    ForEach(listOrders(), id: \.self) { Text(listOrderName(order: $0)).tag($0) }
                }
                .pickerStyle(.menu)
                Picker("Show", systemImage: "line.3.horizontal.decrease", selection: $model.project) {
                    Text("All projects").tag(String?.none)
                    ForEach(model.choices, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                }
                .pickerStyle(.menu)
                Button("Choose several", systemImage: "checkmark.circle") { chosen = [] }.disabled(threads.isEmpty)
            }
            Section {
                Button("Add project", systemImage: "plus") { run(.project) }
                Button("Projects", systemImage: "folder") { open(.page("projects")) }
            }
            Section {
                ForEach(stops(settings: false), id: \.place) { stop in
                    Button(stop.name, systemImage: stop.glyph.symbol ?? "circle") { open(.page(stop.place)) }
                }
            }
            Button("Settings", systemImage: "slider.horizontal.3") { run(.settings) }
        }
    }

    private func begin(_ what: Beginning) {
        switch what {
        case .agent: open(.page("welcome"))
        case .project: run(.project)
        case .thread: compose(nil)
        }
    }

    private func bar(_ ids: Set<String>) -> some View {
        HStack {
            Text(ids.isEmpty ? "Choose threads" : "\(ids.count) chosen").foregroundStyle(Tone.muted)
            Spacer()
            Button("Done") { chosen = nil }.frame(minHeight: 36)
            Menu("Put in a group", systemImage: "folder") {
                ForEach(model.groups, id: \.self) { group in Button(group) { join(Array(ids), group) } }
                Button("New group…", systemImage: "plus") {
                    held.grouping = threads.filter { ids.contains($0.id) }
                    chosen = nil
                }
                Button("Remove from group", systemImage: "folder.badge.minus") { join(Array(ids), nil) }
            }
            .disabled(ids.isEmpty)
        }
        .font(.subheadline)
        .padding(.horizontal, 16)
        .frame(minHeight: 48)
        .glassEffect()
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }

    private func join(_ ids: [String], _ group: String?) {
        model.tell(.shelf(.join(threads: ids, group: group)))
        chosen = nil
    }

    @ViewBuilder private func ground(on: Bool) -> some View {
        if !side {
            Tone.card
        } else {
            RoundedRectangle(cornerRadius: 14).fill(on ? Tone.message : Color.clear)
        }
    }

    private func shown(_ part: ListPart) -> Binding<Bool> {
        let lines = turned.split(separator: "\n").map(String.init)
        let open = lines.contains("+\(part.key)") || (part.opens && !lines.contains("-\(part.key)"))
        return Binding { open } set: { now in
            let others = lines.filter { $0.dropFirst() != part.key }
            turned = (others + [(now ? "+" : "-") + part.key]).suffix(200).joined(separator: "\n")
        }
    }

    @ViewBuilder private func group(_ part: ListPart) -> some View {
        let open = shown(part)
        GroupHeading(part: part, open: open.wrappedValue) { open.wrappedValue.toggle() }
            .listRowBackground(ground(on: false))
            .dropDestination(for: String.self) { items, _ in
                let ids = dragged(items)
                if !ids.isEmpty { join(ids, part.name) }
                return !ids.isEmpty
            }
        if open.wrappedValue { rows(part, inset: 12) }
    }

    private func rows(_ part: ListPart, inset: CGFloat = 0) -> some View {
        ForEach(part.threads, id: \.id) { thread in
            Group {
                if let there = thread.elsewhere {
                    FarRow(thread: thread, there: there) { open(.of(thread)) }
                        .disabled(chosen != nil)
                        .listRowBackground(ground(on: selected == .of(thread)))
                        .accessibilityAddTraits(selected == .of(thread) ? .isSelected : [])
                } else {
                    row(thread, group: part.kind == .group ? nil : thread.group, line: part.kind == .control)
                }
            }
            .padding(.leading, inset)
        }
    }

    private func row(_ thread: Thread, group: String?, line: Bool) -> some View {
        let on = selected == .thread(thread.id)
        return Button { press(thread) } label: {
            HStack(spacing: 10) {
                if let chosen {
                    Image(systemName: chosen.contains(thread.id) ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(chosen.contains(thread.id) ? Tone.info : Tone.faint)
                }
                if line { ControlRow(thread: thread) } else { ThreadRow(thread: thread, repos: model.repos(of: thread), group: group) }
            }
            .opacity(model.link == .unpaired ? 0.45 : 1)
        }
        .listRowBackground(ground(on: on))
        .listRowInsets(EdgeInsets(top: 9, leading: 14, bottom: 9, trailing: 14))
        .accessibilityAddTraits(on || chosen?.contains(thread.id) == true ? .isSelected : [])
        .swipeActions(edge: .trailing) {
            Button("Delete", systemImage: "trash", role: .destructive) { held.deleting = thread }
            if threadCanBePutAway(thread: thread) {
                Button(thread.settled ? "Reopen" : "Settle", systemImage: "checkmark") {
                    model.later(.thread(.settle(thread: thread.id, settled: !thread.settled)))
                }
                .tint(Tone.ok)
            }
        }
        .swipeActions(edge: .leading) {
            Button(thread.pinned ? "Unpin" : "Pin", systemImage: thread.pinned ? "pin.slash" : "pin") {
                model.tell(.thread(.pin(thread: thread.id, pinned: !thread.pinned)))
            }
            .tint(Tone.info)
        }
        .modifier(Holding(thread: thread, held: $held))
        .draggable(carried(thread))
        .dropDestination(for: String.self) { items, _ -> Bool in drop(items, on: thread) }
    }

    private func press(_ thread: Thread) {
        if chosen == nil { return open(.thread(thread.id)) }
        chosen?.formSymmetricDifference([thread.id])
    }

    private static let mark = "shed-ui-threads:"

    private func carried(_ thread: Thread) -> String {
        let all = chosen?.contains(thread.id) == true ? threads.map(\.id).filter { chosen?.contains($0) == true } : [thread.id]
        return Self.mark + all.joined(separator: ",")
    }

    private func dragged(_ items: [String]) -> [String] {
        let ids = items.filter { $0.hasPrefix(Self.mark) }.flatMap { $0.dropFirst(Self.mark.count).split(separator: ",").map(String.init) }
        return ids.filter { id in threads.contains { $0.id == id } }
    }

    private func drop(_ items: [String], on thread: Thread) -> Bool {
        let ids = dragged(items).filter { $0 != thread.id }
        guard !ids.isEmpty else { return false }
        if let group = thread.group { join(ids, group) } else { held.grouping = threads.filter { $0.id == thread.id || ids.contains($0.id) } }
        return true
    }
}

extension ListPart {
    var key: String { "\(kind)/\(kind == .project ? project ?? "" : name)" }

    fileprivate var opens: Bool {
        switch kind {
        case .quiet, .snoozed, .settled: false
        case .project: working > 0 || threads.contains { $0.unread || [.needsYou, .failed].contains(threadStand(thread: $0).stand) }
        default: true
        }
    }
}

struct Held {
    var renaming: Thread?
    var deleting: Thread?
    var grouping: [Thread]?
    var napping: Thread?
    var using: Thread?
    var sharing: Shown?
    var asking: Asked?
}

struct Holding: ViewModifier {
    let thread: Thread
    @Binding var held: Held
    var lead: (name: String, place: String)?
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.contextMenu {
            if let lead { Button(lead.name, systemImage: "arrow.right.circle") { held.sharing = Shown(place: lead.place) } }
            ThreadMenu(
                thread: thread, rename: { held.renaming = thread }, delete: { held.deleting = thread }, group: { held.grouping = [thread] },
                nap: { held.napping = thread }, use: { held.using = thread }, open: { held.sharing = Shown(place: $0) }, ask: { held.asking = Asked(action: $0) }
            )
        } preview: {
            ThreadDetails(thread: thread, repos: model.repos(of: thread), machine: model.snapshot?.host ?? "")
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
                renaming: $held.renaming, deleting: $held.deleting, grouping: $held.grouping, napping: $held.napping, using: $held.using,
                asking: $held.asking
            ))
    }
}

struct ThreadDialogs: ViewModifier {
    @Binding var renaming: Thread?
    @Binding var deleting: Thread?
    @Binding var grouping: [Thread]?
    @Binding var napping: Thread?
    @Binding var using: Thread?
    @Binding var asking: Asked?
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
            .alert("New group", isPresented: Binding { grouping != nil } set: { if !$0 { grouping = nil } }, presenting: grouping) { threads in
                TextField("Name", text: $group)
                Button("Cancel", role: .cancel) { group = "" }
                Button("Create") {
                    model.tell(.shelf(.join(threads: threads.map(\.id), group: group)))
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
            .modifier(Sure(asked: $asking))
            .sheet(isPresented: Binding { using != nil } set: { if !$0 { using = nil } }) {
                if let using { UseView(thread: using).modifier(SheetTrouble()) }
            }
    }

    private func delete(_ thread: Thread, tree: Bool) {
        model.tell(.thread(.delete(thread: thread.id, removeWorktree: tree)))
    }
}

struct Sure: ViewModifier {
    @Binding var asked: Asked?
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content
            .confirmationDialog(
                asked?.action.confirm ?? "", isPresented: Binding { asked != nil } set: { if !$0 { asked = nil } }, titleVisibility: .visible,
                presenting: asked
            ) { sure in
                Button(sure.action.name) { model.tell(.page(.act(act: sure.action.act, args: sure.action.args))) }
            }
    }
}

struct Shown: Identifiable {
    let place: String
    var id: String { place }
}

struct ThreadMenu: View {
    let thread: Thread
    /// Whether the thread is open, which shows its pull requests elsewhere.
    var inside = false
    let rename: () -> Void
    let delete: () -> Void
    let group: () -> Void
    let nap: () -> Void
    let use: () -> Void
    let open: (String) -> Void
    let ask: (Action) -> Void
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
        if threadCanBePutAway(thread: thread) { putAway }
        control
        if !thread.unread, !thread.settled, model.conversation?.thread.id != thread.id {
            Button("Mark as unread", systemImage: "envelope.badge") { model.tell(.thread(.unread(thread: thread.id))) }
        }
        Button("Use in…", systemImage: "text.append", action: use)
        GroupMenu(thread: thread, create: group)
        HomeMenu(thread: thread)
        if !inside { pulls }
        Button("Archive", systemImage: "archivebox") { model.tell(.thread(.archive(thread: thread.id, archived: true))) }
        Button("Continue on another computer", systemImage: "desktopcomputer.and.arrow.down") { open("move/\(thread.id)") }
        Button("Rename", systemImage: "pencil", action: rename)
        Button("Write a new title", systemImage: "sparkles") { model.tell(.thread(.retitle(thread: thread.id))) }
        Button("Report a problem", systemImage: "exclamationmark.bubble") { open("report/\(thread.id)/\(version)") }
        Divider()
        Button("Delete", systemImage: "trash", role: .destructive, action: delete)
    }

    private var version: String {
        let told = { Bundle.main.object(forInfoDictionaryKey: $0) as? String ?? "" }
        return "\(UIDevice.current.model) \(told("CFBundleShortVersionString")) (\(told("CFBundleVersion")))"
    }

    private var control: some View {
        ForEach(model.controlMenu(thread.id), id: \.name) { action in
            Button(action.name, systemImage: ["control.over": "arrow.counterclockwise", "control.off": "xmark.circle"][action.act] ?? "binoculars") {
                if action.confirm == nil { model.tell(.page(.act(act: action.act, args: action.args))) } else { ask(action) }
            }
        }
    }

    @ViewBuilder private var pulls: some View {
        let all = threadPulls(thread: thread)
        if !all.isEmpty {
            Menu("Pull requests", systemImage: "arrow.triangle.pull") {
                ForEach(all, id: \.link) { pull in
                    Button([pull.name, pull.title, pull.state ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")) {
                        if let place = pull.place { open(place) } else if let link = safeLink(pull.link) { openURL(link) }
                    }
                }
            }
        }
    }

    @ViewBuilder private var putAway: some View {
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
