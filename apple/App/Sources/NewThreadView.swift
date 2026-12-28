import ShedFFI
import SwiftUI

struct NewThreadView: View {
    let started: (Spot) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var project: String?
    @State private var choice = Defaults(agent: nil, model: nil, effort: nil, access: .ask, worktree: false)
    @State private var branches: [String] = []
    @State private var base: String?
    @State private var mode: String?
    @State private var more: [String] = []
    @State private var repos: Set<String> = []
    @State private var also: [Picked] = []
    @State private var goal = ""
    @State private var text = ""
    @State private var given: [Given] = []
    @State private var attachments = Attachments()
    @State private var busy = false
    @State private var adding = false
    @State private var placing = false
    @State private var placed = false
    @AppStorage("lastProject") private var lastProject = "-"
    @AppStorage("lastPlace") private var lastPlace = "-"
    @State private var deeper: Deeper?
    @State private var dictation = Dictation()
    @State private var waiting = false
    @FocusState private var typing: Bool

    private enum Deeper: Hashable { case repos, also }

    private var agents: [Agent] { model.snapshot?.agents.filter(\.installed) ?? [] }
    private var empty: Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attachments.items.isEmpty
    }

    private var fleet: Fleet { model.snapshot?.fleet ?? Fleet(computers: [], spread: false) }
    private var projects: [Project] { model.snapshot?.projects.filter { !$0.archived } ?? [] }
    private var newest: String? { projects.max { $0.created < $1.created }?.id }

    var body: some View {
        NavigationStack {
            question
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Tone.bg)
                .contentShape(.rect)
                .onTapGesture { typing = false }
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    VStack(alignment: .leading, spacing: 10) {
                        if !branches.isEmpty { copy.padding(.horizontal, 12) }
                        input
                    }
                    .frame(maxWidth: 752)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
                }
                .navigationTitle("New thread")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
                .navigationDestination(item: $deeper) { deeper in
                    switch deeper {
                    case .repos: ReposView(all: more, taken: $repos)
                    case .also: AlsoView(agents: agents, main: Picked(agent: choice.agent ?? "", model: choice.model), also: $also)
                    }
                }
        }
        .sheet(isPresented: $placing) {
            PlaceView(places: places, goal: $goal).presentationDetents([.medium, .large])
        }
        .sheet(isPresented: $adding) { AddProjectView() }
        .onAppear(perform: prepare)
        .onChange(of: model.given?.id, initial: true) { unpack() }
        .onDisappear { given.forEach { $0.forget() } }
        .onChange(of: [model.snapshot == nil, projects.isEmpty]) { old, _ in if old != [false, false] { prepare() } }
        .onChange(of: choice.agent) { _, _ in
            mode = nil
            if model.agent(choice.agent)?.models.contains(where: { $0.id == choice.model }) != true { choice.model = nil }
            if model.agent(choice.agent)?.efforts.contains(choice.effort ?? "") != true { choice.effort = nil }
        }
        .onChange(of: project) { settle() }
        .task(id: project) { await loadBranches() }
    }

    private var question: some View {
        VStack(spacing: 10) {
            Text(project == nil ? "What next?" : "What next for").font(.title2.weight(.semibold))
            Menu {
                Picker("Project", selection: $project) {
                    ForEach(projects, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                    Text("No project").tag(String?.none)
                }
                Button("Add project", systemImage: "folder.badge.plus") { adding = true }
            } label: {
                Text(projects.first { $0.id == project }?.name ?? "No project")
                    .font(project == nil ? .subheadline : .title2.weight(.semibold))
                    .underline(pattern: .solid, color: Tone.faint)
                    .foregroundStyle(project == nil ? Tone.muted : Tone.fg)
                    .frame(minHeight: 40)
            }
            .accessibilityLabel("Project, \(projects.first { $0.id == project }?.name ?? "none")")
            if places.count > 1 {
                Button { placing = true } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "desktopcomputer")
                        Text(goal == "any" ? "where there is room" : "on \(places.first { $0.id == goal }?.name ?? "")")
                        Image(systemName: "chevron.right").imageScale(.small)
                    }
                    .frame(minHeight: 40)
                }
                .font(.subheadline)
                .foregroundStyle(Tone.muted)
            }
            if project == nil {
                Text("The thread gets a new folder of its own, which you can turn into a project later.")
                    .font(.footnote).foregroundStyle(Tone.faint).multilineTextAlignment(.center).padding(.horizontal, 40)
            }
        }
        .menuOrder(.fixed)
    }

    private var places: [Named] {
        let own = Named(id: "", name: model.snapshot?.host ?? "This computer")
        let any = fleet.spread && project != nil ? [Named(id: "any", name: "Where there is room")] : []
        return fleet.computers.isEmpty ? [own] : any + [own] + fleet.computers
    }

    private var copies: Bool { choice.worktree || !also.isEmpty }

    private var copy: some View {
        HStack(spacing: 16) {
            Menu {
                Picker("Where it works", selection: Binding { copies } set: { choice.worktree = $0 }) {
                    Label("Its own copy", systemImage: "square.on.square").tag(true)
                    Label("The project's folder", systemImage: "folder").tag(false)
                }
                .disabled(!also.isEmpty)
            } label: {
                MenuLabel(text: copies ? "Its own copy" : "The project's folder", symbol: copies ? "square.on.square" : "folder")
            }
            if copies {
                Menu {
                    Picker("From", selection: $base) {
                        Text("Current commit").tag(String?.none)
                        ForEach(branches, id: \.self) { Text($0).tag(String?.some($0)) }
                    }
                } label: {
                    MenuLabel(text: base ?? "Current commit", symbol: "arrow.triangle.branch")
                }
                if !more.isEmpty { Button("\(repos.count) of \(more.count) repositories") { deeper = .repos }.foregroundStyle(Tone.muted) }
            }
        }
        .font(.footnote)
        .frame(minHeight: 32)
        .menuOrder(.fixed)
    }

    private var input: some View {
        SlimInput(
            name: "Say what you want", hint: "Say what you want", text: $text, place: project ?? "", attachments: attachments,
            agent: choice.agent, access: choice.access, dictation: dictation, waiting: $waiting, go: start
        ) { choices } send: {
            Button("Start", systemImage: "arrow.up", action: press)
                .labelStyle(.iconOnly)
                .fontWeight(.semibold)
                .buttonStyle(Solid(round: true))
                .disabled(busy || (empty && !dictation.on) || attachments.waiting || choice.agent == nil)
                .keyboardShortcut(.return, modifiers: .command)
        }
        .focused($typing)
    }

    @ViewBuilder private var choices: some View {
        let agent = model.agent(choice.agent)
        Picker("Agent", selection: $choice.agent) {
            ForEach(agents, id: \.id) { Text(agentName(id: $0.id)).tag(String?.some($0.id)) }
        }
        if let agent, !agent.models.isEmpty {
            Picker("Model", selection: $choice.model) {
                Text("Default model").tag(String?.none)
                ForEach(agent.models, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
            }
            .pickerStyle(.menu)
        }
        if let agent, !agent.efforts.isEmpty {
            Picker("Effort", selection: $choice.effort) {
                Text("Default effort").tag(String?.none)
                ForEach(agent.efforts, id: \.self) { Text($0).tag(String?.some($0)) }
            }
            .pickerStyle(.menu)
        }
        if let agent, agent.modes.count > 1 {
            Picker("Mode", selection: $mode) {
                Text("By the access").tag(String?.none)
                ForEach(agent.modes, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
            }
            .pickerStyle(.menu)
        }
        Picker("Access", selection: $choice.access) {
            Label("Ask first", systemImage: "lock").tag(Access.ask)
            Label("Full access", systemImage: "lock.open").tag(Access.full)
        }
        .pickerStyle(.menu)
        if !branches.isEmpty {
            Button(also.isEmpty ? "Also ask other models" : "Also asks \(also.count) more", systemImage: "person.2") { deeper = .also }
        }
    }

    private func prepare() {
        typing = true
        guard model.snapshot != nil else { return }
        let last = projects.first { $0.id == lastProject }?.id
        if let place = model.place { project = place } else { project = model.project ?? (lastProject == "" ? nil : last ?? newest) }
        model.place = nil
        settle()
        if places.contains(where: { $0.id == lastPlace }) { goal = lastPlace }
    }

    private func unpack() {
        guard let next = model.given else { return }
        model.given = nil
        given.append(next)
        text += text.isEmpty ? next.note.text : "\n\n" + next.note.text
        Task { for file in next.files { await attachments.add(name: file.name, bytes: file.bytes, to: model) } }
    }

    private func settle() {
        if !placed || !places.contains(where: { $0.id == goal }) { goal = fleet.spread && project != nil ? "any" : "" }
        placed = true
        let usual = model.snapshot?.defaults ?? choice
        choice = projects.first { $0.id == project }.map { projectStarts(project: $0, usual: usual) } ?? usual
        if !agents.contains(where: { $0.id == choice.agent }) {
            choice.agent = agents.first { $0.id == "claude-acp" }?.id ?? agents.first?.id
        }
    }

    private func loadBranches() async {
        (branches, base, also) = ([], nil, [])
        (more, repos) = ([], [])
        guard let project else { return }
        if case let .names(names)? = try? await model.attempt(.git(.branches(project: project))) { branches = names }
        if case let .names(names)? = try? await model.attempt(.git(.repos(project: project))) {
            more = names
            repos = names.count > 8 ? [] : Set(names)
        }
    }

    private func press() {
        guard dictation.on else { return start() }
        waiting = true
        dictation.stop()
    }

    private func start() {
        guard let agent = choice.agent, !empty, !attachments.waiting else { return }
        busy = true
        let start = StartThread(
            project: project,
            text: text.trimmingCharacters(in: .whitespacesAndNewlines),
            agent: agent,
            model: choice.model,
            effort: choice.effort,
            access: choice.access,
            mode: mode,
            worktree: choice.worktree && project != nil,
            base: base,
            files: attachments.ready,
            beside: nil, group: nil, also: also.filter { $0 != Picked(agent: agent, model: choice.model) },
            repos: more.isEmpty || (more.count <= 8 && repos.count == more.count) ? nil : more.filter(repos.contains),
            on: goal.isEmpty ? nil : goal
        )
        Task {
            defer { busy = false }
            do {
                let answer = try await model.post(.thread(.start(start)), files: attachments.items.compactMap(\.packed))
                if answer != nil { model.tell(.thread(.setDefaults(defaults: choice))) }
                (lastProject, lastPlace) = (project ?? "", goal)
                if case let .thread(thread)? = answer {
                    started(.thread(thread.id))
                } else if case let .outcome(outcome)? = answer, let place = outcome.place {
                    started(.page(place))
                } else {
                    model.notice = "It starts when your computer can be reached"
                }
                dismiss()
            } catch {
                model.trouble = model.message(error)
            }
        }
    }
}

struct PlaceView: View {
    let places: [Named]
    @Binding var goal: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(places, id: \.id) { place in
                Button {
                    goal = place.id
                    dismiss()
                } label: {
                    HStack(spacing: 12) {
                        Image(systemName: place.id == "any" ? "arrow.triangle.branch" : "desktopcomputer").foregroundStyle(Tone.muted).frame(width: 24)
                        Text(place.name).foregroundStyle(Tone.fg)
                        Spacer()
                        Image(systemName: goal == place.id ? "largecircle.fill.circle" : "circle").foregroundStyle(Tone.fg)
                    }
                    .contentShape(.rect)
                }
                .listRowBackground(Tone.card)
                .accessibilityAddTraits(goal == place.id ? .isSelected : [])
            }
            .modifier(Graphite())
            .navigationTitle("Where it runs")
            .navigationBarTitleDisplayMode(.inline)
        }
    }
}

struct ReposView: View {
    let all: [String]
    @Binding var taken: Set<String>

    var body: some View {
        List(all, id: \.self) { name in
            Toggle(name, isOn: Binding { taken.contains(name) } set: { on in
                if on { taken.insert(name) } else { taken.remove(name) }
            })
        }
        .navigationTitle("Repositories")
        .safeAreaInset(edge: .bottom) {
            Text("The new worktree has these, each on the thread's branch.").font(.footnote).foregroundStyle(Tone.muted).padding()
        }
    }
}

struct AlsoView: View {
    let agents: [Agent]
    let main: Picked
    @Binding var also: [Picked]

    var body: some View {
        List {
            ForEach(agents, id: \.id) { agent in
                Section(agentName(id: agent.id)) {
                    row("Default model", Picked(agent: agent.id, model: nil))
                    ForEach(agent.models, id: \.id) { row($0.name, Picked(agent: agent.id, model: $0.id)) }
                }
            }
        }
        .navigationTitle("Also ask")
        .safeAreaInset(edge: .bottom) {
            Text("Each model gets the prompt in its own thread and worktree.").font(.footnote).foregroundStyle(Tone.muted).padding()
        }
    }

    private func row(_ name: String, _ picked: Picked) -> some View {
        let on = picked == main || also.contains(picked)
        return Button {
            if also.contains(picked) { also.removeAll { $0 == picked } } else { also.append(picked) }
        } label: {
            HStack {
                Text(name)
                Spacer()
                if on { Image(systemName: "checkmark").foregroundStyle(Tone.primary) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(picked == main)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct AddProjectView: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    enum Way: String, CaseIterable { case folder = "Folder", clone = "Clone", new = "New" }

    @State private var way = Way.folder
    @State private var publish = false
    @State private var place = ""
    @State private var parent = "~/Projects"
    @State private var busy = false

    var body: some View {
        NavigationStack {
            Form {
                Picker("Source", selection: $way) {
                    ForEach(Way.allCases, id: \.self) { Text($0.rawValue) }
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                Section {
                    TextField(way == .folder ? "~/Projects/app" : way == .clone ? "Repository address" : "Name", text: $place)
                    if way != .folder { TextField(way == .clone ? "Clone into" : "Create in", text: $parent) }
                    if way == .new { Toggle("Also as a private repository on GitHub", isOn: $publish).tint(Tone.ok) }
                } footer: {
                    Text("Folders are on \(model.snapshot?.host ?? "your computer").")
                }
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            }
            .modifier(Graphite())
            .navigationTitle("Add project")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? "Adding…" : "Add", action: add).disabled(busy || place.isEmpty)
                }
            }
        }
    }

    private func add() {
        busy = true
        Task {
            let call: ProjectCall = switch way {
            case .folder: .add(path: place)
            case .clone: .clone(url: place, parent: parent)
            case .new: .new(name: place, parent: parent, publish: publish)
            }
            if await model.ask(.project(call)) != nil { dismiss() }
            busy = false
        }
    }
}
