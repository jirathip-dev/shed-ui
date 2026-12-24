import ShedFFI
import SwiftUI

struct NewThreadView: View {
    let started: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var project: String?
    @State private var choice = Defaults(agent: nil, model: nil, effort: nil, access: .ask, worktree: false)
    @State private var branches: [String] = []
    @State private var base: String?
    @State private var text = ""
    @State private var attachments = Attachments()
    @State private var busy = false
    @State private var adding = false
    @FocusState private var typing: Bool

    private var agents: [Agent] { model.snapshot?.agents.filter(\.installed) ?? [] }
    private var empty: Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attachments.items.isEmpty
    }

    private var projects: [Project] { model.snapshot?.projects ?? [] }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    PromptField(
                        name: "What should we do?", label: "What should we do?", text: $text, place: project, attachments: attachments,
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
                        }
                    }
                    if !branches.isEmpty {
                        Toggle("New worktree", isOn: $choice.worktree)
                        if choice.worktree {
                            Picker("From", selection: $base) {
                                Text("Current commit").tag(String?.none)
                                ForEach(branches, id: \.self) { Text($0).tag(String?.some($0)) }
                            }
                        }
                    }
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
                        .disabled(busy || empty || attachments.waiting || project == nil || choice.agent == nil)
                }
            }
        }
        .sheet(isPresented: $adding) { AddProjectView() }
        .onAppear(perform: prepare)
        .onChange(of: projects) { if project == nil { project = projects.first?.id } }
        .onChange(of: choice.agent) { _, _ in
            if model.agent(choice.agent)?.models.contains(where: { $0.id == choice.model }) != true { choice.model = nil }
            if model.agent(choice.agent)?.efforts.contains(choice.effort ?? "") != true { choice.effort = nil }
        }
        .onChange(of: project) { settle() }
        .task(id: project) { await loadBranches() }
    }

    private func prepare() {
        project = model.project ?? projects.last?.id
        typing = true
        settle()
    }

    private func settle() {
        let own = projects.first { $0.id == project }?.defaults
        choice = own ?? model.snapshot?.defaults ?? choice
        if !agents.contains(where: { $0.id == choice.agent }) {
            choice.agent = agents.first { $0.id == "claude-acp" }?.id ?? agents.first?.id
        }
    }

    private func loadBranches() async {
        (branches, base) = ([], nil)
        guard let project else { return }
        if case let .names(names)? = try? await model.attempt(.git(.branches(project: project))) { branches = names }
    }

    private func start() {
        guard let project, let agent = choice.agent else { return }
        busy = true
        let start = StartThread(
            project: project,
            text: text.trimmingCharacters(in: .whitespacesAndNewlines),
            agent: agent,
            model: choice.model,
            effort: choice.effort,
            access: choice.access,
            worktree: choice.worktree && !branches.isEmpty,
            base: base,
            files: attachments.ready,
            beside: nil
        )
        Task {
            if case let .thread(thread)? = await model.ask(.thread(.start(start))) {
                model.tell(.thread(.setDefaults(defaults: choice)))
                started(thread.id)
                dismiss()
            }
            busy = false
        }
    }
}

struct AddProjectView: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var clones = false
    @State private var place = ""
    @State private var parent = "~/Projects"
    @State private var busy = false

    var body: some View {
        NavigationStack {
            Form {
                Picker("Source", selection: $clones) {
                    Text("Folder").tag(false)
                    Text("Clone").tag(true)
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                Section {
                    TextField(clones ? "Repository address" : "~/Projects/app", text: $place)
                    if clones { TextField("Clone into", text: $parent) }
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
            let command: Command = clones ? .project(.clone(url: place, parent: parent)) : .project(.add(path: place))
            if await model.ask(command) != nil { dismiss() }
            busy = false
        }
    }
}
