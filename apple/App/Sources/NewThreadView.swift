import ShedFFI
import SwiftUI

@Observable
final class Fresh {
    let id = UUID()
    var text = ""
    var project: String?
    var choice = Defaults(agent: nil, model: nil, effort: nil, access: .ask, worktree: false)
    var base: String?
    var mode: String?
    var branches: [String] = []
    var more: [String] = []
    var repos: Set<String> = []
    var also: [Picked] = []
    var goal = ""
    var placed = false
    var read = false
    var given: [Given] = []
    var stays = false
    var busy = false
    var left = false
    var failed = false
    let attachments = Attachments()

    var empty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attachments.items.isEmpty }
}

struct NewThreadView: View {
    let started: (Spot) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var adding = false
    @State private var placing = false
    @AppStorage("lastProject") private var lastProject = "-"
    @AppStorage("lastPlace") private var lastPlace = "-"
    @State private var deeper: Deeper?
    @State private var dictation = Dictation()
    @State private var waiting = false
    @FocusState private var typing: Bool

    private enum Deeper: Hashable { case repos, also }

    private var agents: [Agent] { model.snapshot?.agents.filter(\.installed) ?? [] }
    private var fresh: Fresh { model.fresh }
    private var attachments: Attachments { fresh.attachments }

    private func bound<T>(_ path: ReferenceWritableKeyPath<Fresh, T>) -> Binding<T> {
        let fresh = model.fresh
        return Binding { fresh[keyPath: path] } set: { fresh[keyPath: path] = $0 }
    }

    private var fleet: Fleet { model.snapshot?.fleet ?? Fleet(computers: [], spread: false) }
    private var projects: [Project] { model.snapshot?.projects.filter { !$0.archived } ?? [] }
    private var gone: Bool { model.snapshot != nil && fresh.project != nil && !projects.contains { $0.id == fresh.project } }
    private var newest: String? { projects.max { $0.created < $1.created }?.id }

    var body: some View {
        NavigationStack {
            question
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Tone.bg)
                .contentShape(.rect)
                .onTapGesture { typing = false }
                .disabled(fresh.busy)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    VStack(alignment: .leading, spacing: 10) {
                        if !fresh.branches.isEmpty && !gone { copy.padding(.horizontal, 12) }
                        input
                    }
                    .frame(maxWidth: 752)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
                    .disabled(fresh.busy)
                }
                .navigationTitle("New thread")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                    if fresh.busy {
                        ToolbarItem(placement: .primaryAction) { ProgressView() }
                    } else if !fresh.empty {
                        ToolbarItem(placement: .primaryAction) { Button("Discard", role: .destructive, action: discard) }
                    }
                }
                .navigationDestination(item: $deeper) { deeper in
                    switch deeper {
                    case .repos: ReposView(all: fresh.more, taken: bound(\.repos))
                    case .also: AlsoView(agents: agents, main: Picked(agent: fresh.choice.agent ?? "", model: fresh.choice.model), also: bound(\.also))
                    }
                }
        }
        .sheet(isPresented: $placing) {
            PlaceView(places: places, goal: bound(\.goal)).presentationDetents([.medium, .large])
        }
        .sheet(isPresented: $adding) { AddProjectView { fresh.project = $0.id }.modifier(SheetTrouble()) }
        .onAppear(perform: prepare)
        .onChange(of: model.given?.id, initial: true) { unpack() }
        .onChange(of: [fresh.busy, fresh.empty]) { unpack() }
        .onDisappear(perform: leave)
        .onChange(of: model.snapshot == nil) { _, none in if !none { prepare() } }
        .onChange(of: fresh.choice.agent) { _, _ in
            fresh.mode = nil
            if model.agent(fresh.choice.agent)?.models.contains(where: { $0.id == fresh.choice.model }) != true { fresh.choice.model = nil }
            if model.agent(fresh.choice.agent)?.efforts.contains(fresh.choice.effort ?? "") != true { fresh.choice.effort = nil }
        }
        .onChange(of: fresh.project) { settle() }
        .task(id: "\(fresh.id) \(fresh.project ?? "")") { await loadBranches() }
    }

    private var question: some View {
        VStack(spacing: 10) {
            Text(fresh.project == nil ? "What next?" : "What next for").font(.title2.weight(.semibold))
            Menu {
                Picker("Project", selection: bound(\.project)) {
                    ForEach(projects, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
                    Text("No project").tag(String?.none)
                }
                Button("Add project", systemImage: "folder.badge.plus") { (typing, adding) = (false, true) }
            } label: {
                Text(projects.first { $0.id == fresh.project }?.name ?? (gone ? "Choose a project" : "No project"))
                    .font(fresh.project == nil ? .subheadline : .title2.weight(.semibold))
                    .underline(pattern: .solid, color: Tone.faint)
                    .foregroundStyle(fresh.project == nil ? Tone.muted : Tone.fg)
                    .frame(minHeight: 40)
            }
            .accessibilityLabel("Project, \(projects.first { $0.id == fresh.project }?.name ?? (gone ? "not chosen" : "none"))")
            if places.count > 1 {
                Button { placing = true } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "desktopcomputer")
                        Text(fresh.goal == "any" ? "where there is room" : "on \(places.first { $0.id == fresh.goal }?.name ?? "")")
                        Image(systemName: "chevron.right").imageScale(.small)
                    }
                    .frame(minHeight: 40)
                }
                .font(.subheadline)
                .foregroundStyle(Tone.muted)
            }
            if gone {
                Text("The project of this thread is archived or removed. Choose where it goes.")
                    .font(.footnote).foregroundStyle(Tone.need).multilineTextAlignment(.center).padding(.horizontal, 40)
            } else if fresh.failed, model.given != nil {
                Text("What you shared waits until this one is sent or discarded.")
                    .font(.footnote).foregroundStyle(Tone.need).multilineTextAlignment(.center).padding(.horizontal, 40)
            } else if fresh.project == nil {
                Text("The thread gets a new folder of its own, which you can turn into a project later.")
                    .font(.footnote).foregroundStyle(Tone.faint).multilineTextAlignment(.center).padding(.horizontal, 40)
            }
        }
        .menuOrder(.fixed)
    }

    private var places: [Named] {
        let own = Named(id: "", name: model.snapshot?.host ?? "This computer")
        let any = fleet.spread && fresh.project != nil ? [Named(id: "any", name: "Where there is room")] : []
        return fleet.computers.isEmpty ? [own] : any + [own] + fleet.computers
    }

    private var copies: Bool { fresh.choice.worktree || !fresh.also.isEmpty }

    private var copy: some View {
        HStack(spacing: 16) {
            Menu {
                Picker("Where it works", selection: Binding { copies } set: { fresh.choice.worktree = $0 }) {
                    Label("Its own copy", systemImage: "square.on.square").tag(true)
                    Label("The project's folder", systemImage: "folder").tag(false)
                }
                .disabled(!fresh.also.isEmpty)
            } label: {
                MenuLabel(text: copies ? "Its own copy" : "The project's folder", symbol: copies ? "square.on.square" : "folder")
            }
            if copies {
                Menu {
                    Picker("From", selection: bound(\.base)) {
                        Text("Current commit").tag(String?.none)
                        ForEach(fresh.branches, id: \.self) { Text($0).tag(String?.some($0)) }
                    }
                } label: {
                    MenuLabel(text: fresh.base ?? "Current commit", symbol: "arrow.triangle.branch")
                }
                if !fresh.more.isEmpty { Button("\(fresh.repos.count) of \(fresh.more.count) repositories") { deeper = .repos }.foregroundStyle(Tone.muted) }
            }
        }
        .font(.footnote)
        .frame(minHeight: 32)
        .menuOrder(.fixed)
    }

    private var input: some View {
        SlimInput(
            name: "Say what you want", hint: "Say what you want", text: bound(\.text), place: fresh.project ?? "", attachments: attachments,
            agent: fresh.choice.agent, access: fresh.choice.access, dictation: dictation, waiting: $waiting, go: start
        ) { choices } send: {
            Button("Start", systemImage: "arrow.up", action: press)
                .labelStyle(.iconOnly)
                .fontWeight(.semibold)
                .buttonStyle(Solid(round: true))
                .disabled(fresh.busy || (fresh.empty && !dictation.on) || attachments.waiting || fresh.choice.agent == nil || gone)
                .keyboardShortcut(.return, modifiers: .command)
        }
        .focused($typing)
    }

    @ViewBuilder private var choices: some View {
        let agent = model.agent(fresh.choice.agent)
        Picker("Agent", selection: bound(\.choice.agent)) {
            ForEach(agents, id: \.id) { Text(agentName(id: $0.id)).tag(String?.some($0.id)) }
        }
        if let agent, !agent.models.isEmpty {
            Picker("Model", selection: bound(\.choice.model)) {
                Text("Default model").tag(String?.none)
                ForEach(agent.models, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
            }
            .pickerStyle(.menu)
        }
        if let agent, !agent.efforts.isEmpty {
            Picker("Effort", selection: bound(\.choice.effort)) {
                Text("Default effort").tag(String?.none)
                ForEach(agent.efforts, id: \.self) { Text($0).tag(String?.some($0)) }
            }
            .pickerStyle(.menu)
        }
        if let agent, agent.modes.count > 1 {
            Picker("Mode", selection: bound(\.mode)) {
                Text("By the access").tag(String?.none)
                ForEach(agent.modes, id: \.id) { Text($0.name).tag(String?.some($0.id)) }
            }
            .pickerStyle(.menu)
        }
        Picker("Access", selection: bound(\.choice.access)) {
            Label("Ask first", systemImage: "lock").tag(Access.ask)
            Label("Full access", systemImage: "lock.open").tag(Access.full)
        }
        .pickerStyle(.menu)
        if !fresh.branches.isEmpty {
            Button(fresh.also.isEmpty ? "Also ask other models" : "Also asks \(fresh.also.count) more", systemImage: "person.2") { deeper = .also }
        }
    }

    private func prepare() {
        typing = true
        fresh.left = false
        guard model.snapshot != nil, !fresh.busy else { return }
        let place = model.place
        model.place = nil
        if fresh.placed, !fresh.empty, place == nil || place == .some(fresh.project) {
            if !places.contains(where: { $0.id == fresh.goal }) { fresh.goal = "" }
            return
        }
        let last = projects.first { $0.id == lastProject }?.id
        let filtered = projects.first { $0.id == model.project }?.id
        fresh.project = place ?? filtered ?? (lastProject == "" ? nil : last ?? newest)
        settle()
        if places.contains(where: { $0.id == lastPlace }) { fresh.goal = lastPlace }
    }

    private func unpack() {
        guard !fresh.busy, !fresh.failed || fresh.empty, let next = model.given else { return }
        model.given = nil
        fresh.given.append(next)
        fresh.text += fresh.text.isEmpty ? next.note.text : "\n\n" + next.note.text
        let attachments = attachments
        Task { for file in next.files { await attachments.add(name: file.name, bytes: file.bytes, to: model) } }
    }

    private func leave() {
        fresh.left = true
        if !fresh.stays { drop(fresh) }
        fresh.stays = false
    }

    private func discard() {
        drop(fresh)
        model.fresh = Fresh()
        guard model.given != nil else { return dismiss() }
        prepare()
        unpack()
    }

    private func drop(_ draft: Fresh) {
        draft.given.forEach { $0.forget() }
        draft.given = []
    }

    private func settle() {
        if !fresh.placed || !places.contains(where: { $0.id == fresh.goal }) { fresh.goal = fleet.spread && fresh.project != nil ? "any" : "" }
        fresh.placed = true
        (fresh.base, fresh.mode, fresh.also, fresh.repos, fresh.read) = (nil, nil, [], [], false)
        (fresh.branches, fresh.more) = ([], [])
        let usual = model.snapshot?.defaults ?? fresh.choice
        fresh.choice = projects.first { $0.id == fresh.project }.map { projectStarts(project: $0, usual: usual) } ?? usual
        if !agents.contains(where: { $0.id == fresh.choice.agent }) {
            fresh.choice.agent = agents.first { $0.id == "claude-acp" }?.id ?? agents.first?.id
        }
    }

    private func loadBranches() async {
        let fresh = fresh
        guard let project = fresh.project else { return }
        if case let .names(names)? = try? await model.attempt(.git(.branches(project: project))) {
            guard fresh.project == project else { return }
            fresh.branches = names
        }
        if case let .names(names)? = try? await model.attempt(.git(.repos(project: project))) {
            guard fresh.project == project else { return }
            (fresh.more, fresh.repos) = (names, fresh.repos.intersection(names))
            if !fresh.read { (fresh.repos, fresh.read) = (names.count > 8 ? [] : Set(names), true) }
        }
    }

    private func press() {
        guard dictation.on else { return start() }
        waiting = true
        dictation.stop()
    }

    private func start() {
        guard let agent = fresh.choice.agent, !fresh.empty, !attachments.waiting, !gone else { return }
        let sent = fresh
        let more = sent.more
        (sent.busy, sent.failed) = (true, false)
        let start = StartThread(
            project: fresh.project,
            text: sent.text.trimmingCharacters(in: .whitespacesAndNewlines),
            agent: agent,
            model: fresh.choice.model,
            effort: fresh.choice.effort,
            access: fresh.choice.access,
            mode: fresh.mode,
            worktree: fresh.choice.worktree && fresh.project != nil,
            base: fresh.base,
            files: attachments.ready,
            beside: nil, group: nil, also: fresh.also.filter { $0 != Picked(agent: agent, model: fresh.choice.model) },
            repos: more.isEmpty || (more.count <= 8 && fresh.repos.count == more.count) ? nil : more.filter(fresh.repos.contains),
            on: fresh.goal.isEmpty ? nil : fresh.goal
        )
        Task {
            defer { sent.busy = false }
            do {
                let answer = try await model.post(.thread(.start(start)), files: sent.attachments.items.compactMap(\.packed))
                guard model.fresh === sent else { return }
                if answer != nil { model.tell(.thread(.setDefaults(defaults: sent.choice))) }
                (lastProject, lastPlace) = (sent.project ?? "", sent.goal)
                drop(sent)
                model.fresh = Fresh()
                guard !sent.left else { return model.place = nil }
                if model.given != nil || model.place != nil {
                    model.notice = "The thread before this one has started"
                    return prepare()
                }
                if case let .thread(thread)? = answer {
                    started(.thread(thread.id))
                } else if case let .outcome(outcome)? = answer, let place = outcome.place {
                    started(.page(place))
                } else {
                    model.notice = "It starts when your computer can be reached"
                }
                dismiss()
            } catch {
                guard model.fresh === sent else { return }
                sent.failed = true
                model.place = nil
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
        .modifier(Fading())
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
        .modifier(Fading())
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
