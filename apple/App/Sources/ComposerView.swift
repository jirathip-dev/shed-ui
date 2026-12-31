import ShedFFI
import SwiftUI

struct ComposerView: View {
    let conversation: Conversation
    let attachments: Attachments
    let aside: (String) -> Void
    @Environment(Model.self) private var model
    @State private var dictation = Dictation()
    @State private var waiting = false
    @AppStorage("follow") private var follow = Follow.steer

    private var thread: Thread { conversation.thread }
    private var text: String {
        get { model.drafts[thread.id] ?? "" }
        nonmutating set {
            model.drafts[thread.id] = newValue
            model.writes(thread.id, newValue)
        }
    }

    private var busy: Bool { thread.status.busy }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !busy, text.isEmpty, let next = thread.next { suggestion(next) }
            SlimInput(
                name: "Message", hint: "Message", text: Binding { text } set: { text = $0 }, place: thread.id, commands: commands,
                attachments: attachments, agent: thread.agent, access: thread.access, dictation: dictation, waiting: $waiting, go: { send() }
            ) { pickers } send: { sendButton }
        }
    }

    private func suggestion(_ next: String) -> some View {
        HStack(spacing: 8) {
            Button { text = next } label: {
                Label(next, systemImage: "sparkles").lineLimit(2).frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityHint("Writes this in the message")
            Button("Dismiss the suggestion", systemImage: "xmark") { model.tell(.write(.dismiss(thread: thread.id))) }
                .labelStyle(.iconOnly)
        }
        .font(.subheadline)
        .foregroundStyle(Tone.muted)
        .buttonStyle(.plain)
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .modifier(Pane())
    }

    private var sendButton: some View {
        let empty = !dictation.on && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && attachments.items.isEmpty
        let stops = busy && empty
        return Group {
            if busy, !empty, !dictation.on {
                Menu("Send", systemImage: "arrow.up") {
                    Button(follow == .steer ? "Send after this turn" : "Send now") { send(other: true) }
                } primaryAction: {
                    send()
                }
            } else {
                Button(stops ? "Stop" : "Send", systemImage: stops ? "stop.fill" : "arrow.up") {
                    if stops {
                        model.tell(.thread(.stop(thread: thread.id)))
                    } else if dictation.on {
                        waiting = true
                        dictation.stop()
                    } else {
                        send()
                    }
                }
            }
        }
        .labelStyle(.iconOnly)
        .fontWeight(.semibold)
        .buttonStyle(Solid(bad: stops, round: true))
        .disabled((empty && !busy) || attachments.waiting)
        .keyboardShortcut(.return, modifiers: .command)
    }

    private static let own = [
        Named(id: "side", name: "Ask beside this thread, without adding to it"),
        Named(id: "btw", name: "The same as /side"),
        Named(id: "fork", name: "Go on from the last reply in a new thread"),
        Named(id: "clear", name: "Start a new session here. The agent forgets what is above"),
    ]

    private var commands: [Named] {
        Self.own + conversation.commands.filter { given in !Self.own.contains { "/\($0.id)" == given.id || $0.id == given.id } }
    }

    private func command(_ prompt: String) -> Bool {
        let parts = prompt.split(maxSplits: 1, whereSeparator: \.isWhitespace)
        guard attachments.items.isEmpty, let word = parts.first else { return false }
        let rest = parts.count > 1 ? String(parts[1]) : ""
        switch word {
        case "/side" where rest.isEmpty, "/btw" where rest.isEmpty: aside("")
        case "/side", "/btw": Task { if await !model.aside(of: thread.id, asking: rest) { aside(rest) } }
        case "/fork": Task { await model.fork(thread.id, at: nil) }
        case "/clear": model.tell(.thread(.clear(thread: thread.id)))
        default: return false
        }
        return true
    }

    private func send(other: Bool = false) {
        let prompt = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty || !attachments.items.isEmpty else { return }
        if command(prompt) {
            text = ""
            return
        }
        let now = (follow == .steer) != other
        let files = attachments.take()
        text = ""
        Task {
            let call = ThreadCall.send(thread: thread.id, text: prompt, files: files.compactMap(\.upload), now: now)
            do {
                _ = try await model.post(.thread(call), files: files.compactMap(\.packed))
            } catch {
                model.trouble = model.message(error)
                text = [prompt, text].filter { !$0.isEmpty }.joined(separator: "\n\n")
                attachments.restore(files)
            }
        }
    }

    @ViewBuilder private var pickers: some View {
        let agent = model.agent(thread.agent)
        ModelMenu(thread: thread)
        if let efforts = agent?.efforts, !efforts.isEmpty {
            PickerMenu(
                label: effortName(thread.effort), symbol: "gauge.medium", options: efforts.map { Named(id: $0, name: $0) }, chosen: thread.effort
            ) {
                model.tell(.thread(.setEffort(thread: thread.id, effort: $0)))
            }
        }
        AccessMenu(access: thread.access) { model.tell(.thread(.setAccess(thread: thread.id, access: $0))) }
        if conversation.modes.count > 1 {
            PickerMenu(
                label: conversation.modes.first { $0.id == conversation.mode }?.name ?? "Mode",
                symbol: "hand.raised",
                options: conversation.modes,
                chosen: conversation.mode
            ) { model.tell(.thread(.setMode(thread: thread.id, mode: $0))) }
        }
    }
}

func effortName(_ effort: String?) -> String {
    effort.flatMap { $0 == "default" ? nil : $0 } ?? "Default effort"
}

struct ModelMenu: View {
    let thread: Thread
    @Environment(Model.self) private var model

    var body: some View {
        let own = model.agent(thread.agent)?.models ?? []
        let others = model.snapshot?.agents.filter { $0.installed && $0.id != thread.agent } ?? []
        Menu {
            if own.isEmpty { Text("Models show after the first turn") }
            ForEach(own, id: \.id) { option in
                Toggle(option.name, isOn: Binding { option.id == thread.model } set: { _ in
                    model.tell(.thread(.setModel(thread: thread.id, model: option.id)))
                })
            }
            if !others.isEmpty {
                Section("Go on with another agent") {
                    ForEach(others, id: \.id) { agent in
                        Menu(agentName(id: agent.id)) {
                            Button("Default model") { change(to: agent.id, nil) }
                            ForEach(agent.models, id: \.id) { option in
                                Button(option.name) { change(to: agent.id, option.id) }
                            }
                        }
                    }
                }
            }
        } label: {
            MenuLabel(text: "\(agentName(id: thread.agent)) · \(model.modelName(thread.agent, thread.model))", symbol: "sparkle")
        }
    }

    private func change(to agent: String, _ chosen: String?) {
        model.tell(.thread(.setAgent(thread: thread.id, agent: agent, model: chosen)))
    }
}

struct PickerMenu: View {
    let label: String
    var symbol: String?
    let options: [Named]
    let chosen: String?
    let choose: (String) -> Void

    var body: some View {
        Menu {
            if options.isEmpty { Text("Models show after the first turn") }
            ForEach(options, id: \.id) { option in
                Toggle(option.name, isOn: Binding { option.id == chosen } set: { _ in choose(option.id) })
            }
        } label: {
            MenuLabel(text: label, symbol: symbol)
        }
    }
}

struct AccessMenu: View {
    let access: Access
    let choose: (Access) -> Void

    var body: some View {
        Menu {
            Toggle("Ask before commands and edits", systemImage: "lock", isOn: Binding { access == .ask } set: { _ in choose(.ask) })
            Toggle("Full access: never ask", systemImage: "lock.open", isOn: Binding { access == .full } set: { _ in choose(.full) })
        } label: {
            MenuLabel(text: access == .ask ? "Ask first" : "Full access", symbol: access == .ask ? "lock" : "lock.open")
        }
    }
}

struct MenuLabel: View {
    let text: String
    var symbol: String?

    var body: some View {
        HStack(spacing: 4) {
            if let symbol { Image(systemName: symbol) }
            Text(text).lineLimit(1)
            Image(systemName: "chevron.down").imageScale(.small)
        }
        .foregroundStyle(Tone.muted)
    }
}
