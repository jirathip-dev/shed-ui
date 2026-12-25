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
    @FocusState private var typing: Bool

    private var agents: [Agent] { model.snapshot?.agents.filter(\.installed) ?? [] }
    private var empty: Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attachments.items.isEmpty
    }

    private var fleet: Fleet { model.snapshot?.fleet ?? Fleet(computers: [], spread: false) }
    private var projects: [Project] { model.snapshot?.projects.filter { !$0.archived } ?? [] }
    private var newest: String? { projects.max { $0.created < $1.created }?.id }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    PromptField(
                        name: "What should we do?", label: "What should we do?", text: $text, place: project ?? "", attachments: attachments,
                        lines: 4 ... 12
                    )
                        .focused($typing)
                    AttachmentStrip(attachments: attachments)
                    AttachMenu(attachments: attachments).labelStyle(.titleAndIcon)
                }
                Section {
                    if projects.isEmpty {
                        Button("Add project") { adding = true }
                    } else {
                        Picker("Project", selection: $project) {
                            ForEach(projects, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                            Text("No project").tag(String?.none)
                        }
                    }
                    if !branches.isEmpty {
                        Toggle("New worktree", isOn: Binding { choice.worktree || !also.isEmpty } set: { choice.worktree = $0 })
                            .disabled(!also.isEmpty)
                        if choice.worktree || !also.isEmpty {
                            Picker("From", selection: $base) {
                                Text("Current commit").tag(String?.none)
                                ForEach(branches, id: \.self) { Text($0).tag(String?.some($0)) }
                            }
                            if !more.isEmpty {
                                NavigationLink { ReposView(all: more, taken: $repos) } label: {
                                    LabeledContent("Repositories", value: "\(repos.count) of \(more.count)")
                                }
                            }
                        }
                    }
                    if !fleet.computers.isEmpty {
                        Picker("Computer", selection: $goal) {
                            if fleet.spread, project != nil { Text("Where there is room").tag("any") }
                            Text(model.snapshot?.host ?? "This computer").tag("")
                            ForEach(fleet.computers, id: \.id) { Text($0.name).tag($0.id) }
                        }
                    }
                } footer: {
                    if project == nil { Text("The thread gets a new folder of its own, which you can turn into a project later.") }
                }
                Section {
                    Picker("Agent", selection: $choice.agent) {
                        ForEach(agents, id: \.id) { Text(agentName(id: $0.id)).tag(String?.some($0.id)) }
                    }
                    if let agent = model.agent(choice.agent) {
                        Picker("Model", selection: $choice.model) {
                            Text("Default model").tag(String?.none)
                            ForEach(agent.models, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                        }
                        if !agent.efforts.isEmpty {
                            Picker("Effort", selection: $choice.effort) {
                                Text("Default effort").tag(String?.none)
                                ForEach(agent.efforts, id: \.self) { Text($0).tag(String?.some($0)) }
                            }
                        }
                    }
                    if let modes = model.agent(choice.agent)?.modes, modes.count > 1 {
                        Picker("Mode", selection: $mode) {
                            Text("By the access").tag(String?.none)
                            ForEach(modes, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                        }
                    }
                    if !branches.isEmpty {
                        NavigationLink {
                            AlsoView(agents: agents, main: Picked(agent: choice.agent ?? "", model: choice.model), also: $also)
                        } label: {
                            LabeledContent("Also ask", value: also.isEmpty ? "No other model" : "\(also.count) more")
                        }
                    }
                    Picker("Access", selection: $choice.access) {
                        Text("Ask first").tag(Access.ask)
                        Text("Full access").tag(Access.full)
                    }
                }
            }
            .navigationTitle("New thread")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Start", action: start)
                        .disabled(busy || empty || attachments.waiting || choice.agent == nil)
                }
            }
        }
        .sheet(isPresented: $adding) { AddProjectView() }
        .onAppear(perform: prepare)
        .onChange(of: model.given?.id, initial: true) { unpack() }
        .onDisappear { given.forEach { $0.forget() } }
        .onChange(of: projects) { old, _ in if old.isEmpty { project = newest } }
        .onChange(of: choice.agent) { _, _ in
            mode = nil
            if model.agent(choice.agent)?.models.contains(where: { $0.id == choice.model }) != true { choice.model = nil }
            if model.agent(choice.agent)?.efforts.contains(choice.effort ?? "") != true { choice.effort = nil }
        }
        .onChange(of: project) { settle() }
        .task(id: project) { await loadBranches() }
    }

    private func prepare() {
        if let place = model.place { project = place } else { project = model.project ?? newest }
        model.place = nil
        typing = true
        settle()
    }

    private func unpack() {
        guard let next = model.given else { return }
        model.given = nil
        given.append(next)
        text += text.isEmpty ? next.note.text : "\n\n" + next.note.text
        Task { for file in next.files { await attachments.add(name: file.name, bytes: file.bytes, to: model) } }
    }

    private func settle() {
        goal = fleet.spread && project != nil ? "any" : ""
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

    private func start() {
        guard let agent = choice.agent else { return }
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
                    if way == .new { Toggle("Also as a private repository on GitHub", isOn: $publish) }
                } footer: {
                    Text("Folders are on \(model.snapshot?.host ?? "your Mac").")
                }
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            }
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
