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
    @AppStorage("dictation") private var dictates = true
    @AppStorage("language") private var language = ""
    @AppStorage("writes") private var writes = Writes.near

    private var thread: Thread { conversation.thread }
    private var text: String {
        get { model.drafts[thread.id] ?? "" }
        nonmutating set { model.drafts[thread.id] = newValue }
    }

    private var busy: Bool { thread.status.busy }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            AttachmentStrip(attachments: attachments)
            if dictation.on { DictationBar(dictation: dictation) }
            if !busy, text.isEmpty, let next = thread.next { suggestion(next) }
            PromptField(
                name: "Message",
                label: "Ask anything. @ files, # pull requests",
                text: Binding { text } set: { text = $0 },
                place: thread.id,
                commands: commands,
                attachments: attachments,
                lines: 1 ... 8
            )
            HStack(spacing: 10) {
                AttachMenu(attachments: attachments).foregroundStyle(Tone.muted)
                ScrollView(.horizontal) {
                    HStack(spacing: 14) { pickers }.font(.footnote)
                }
                .scrollIndicators(.hidden)
                if dictates { micButton }
                sendButton
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Tone.card, in: .rect(cornerRadius: 20))
        .overlay { RoundedRectangle(cornerRadius: 20).stroke(Tone.border) }
        .onDisappear { dictation.cancel() }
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
    }

    private var micButton: some View {
        Button(dictation.on ? "Stop and write it down" : "Dictate", systemImage: dictation.on ? "stop.circle" : "mic") {
            if dictation.on { dictation.stop() } else { dictate() }
        }
        .labelStyle(Reachable())
        .padding(-9.5)
        .foregroundStyle(dictation.on ? Tone.bad : Tone.muted)
        .disabled(dictation.stage == .finishing)
    }

    private func dictate() {
        guard writes != .near else { return dictation.write(language: language, model: model, done: take) }
        let lost = Trouble.Offline(message: "The recording could not be sent")
        dictation.record { sound, trouble in
            guard let sound else { return take("", trouble) }
            if writes == .sound {
                let before = attachments.ready.count
                await attachments.add(name: "Dictation.wav", bytes: sound, to: model)
                return take("", attachments.ready.count > before ? nil : lost)
            }
            guard let upload = await model.upload(name: "Dictation.wav", bytes: sound) else { return take("", lost) }
            do {
                let answer = try await model.attempt(.write(.hear(upload: upload, language: language)))
                if case let .text(said) = answer { take(said, nil) }
            } catch {
                take("", error)
            }
        }
    }

    private func take(_ said: String, _ trouble: Error?) {
        if let trouble { model.trouble = model.message(trouble) }
        let before = text
        if !said.isEmpty { text += (text.isEmpty || text.last?.isWhitespace == true ? "" : " ") + said }
        if waiting, trouble == nil { send() } else if !said.isEmpty { tidy(said, after: before) }
        waiting = false
    }

    private func tidy(_ said: String, after before: String) {
        Task {
            guard case let .text(tidied)? = try? await model.attempt(.write(.tidy(text: said, before: before))), tidied != said,
                  let place = text.range(of: said, options: .backwards) else { return }
            text.replaceSubrange(place, with: tidied)
        }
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
        .buttonStyle(.borderedProminent)
        .buttonBorderShape(.circle)
        .tint(stops ? Tone.bad : Tone.primary)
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
                if text.isEmpty { text = prompt }
                attachments.restore(files)
            }
        }
    }

    @ViewBuilder private var pickers: some View {
        let agent = model.agent(thread.agent)
        ModelMenu(thread: thread)
        if let efforts = agent?.efforts, !efforts.isEmpty {
            PickerMenu(label: effortName(thread.effort), options: efforts.map { Named(id: $0, name: $0) }, chosen: thread.effort) {
                model.tell(.thread(.setEffort(thread: thread.id, effort: $0)))
            }
        }
        AccessMenu(access: thread.access) { model.tell(.thread(.setAccess(thread: thread.id, access: $0))) }
        if conversation.modes.count > 1 {
            PickerMenu(
                label: conversation.modes.first { $0.id == conversation.mode }?.name ?? "Mode",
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
