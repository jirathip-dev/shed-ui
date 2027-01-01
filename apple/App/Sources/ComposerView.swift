import ShedFFI
import SwiftUI

struct ComposerView: View {
    let conversation: Conversation
    let attachments: Attachments
    let aside: (String) -> Void
    @Environment(Model.self) private var model
    @State private var dictation = Dictation()
    @State private var waiting = false
    @State private var choosing = false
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
                attachments: attachments, agent: thread.agent, access: thread.access, dictation: dictation, waiting: $waiting, go: { send() }, choose: { choosing = true }
            ) { sendButton }
        }
        .sheet(isPresented: $choosing) { sheet }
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

    private var sheet: some View {
        ModelSheet(
            now: Defaults(agent: thread.agent, model: thread.model, effort: thread.effort, access: thread.access, worktree: false),
            modes: conversation.modes, mode: conversation.mode, goesOn: true
        ) { pick in
            let id = thread.id
            let call: ThreadCall
            switch pick {
            case let .model(agent, chosen) where agent != thread.agent: call = .setAgent(thread: id, agent: agent, model: chosen)
            case let .model(_, chosen?): call = .setModel(thread: id, model: chosen)
            case let .effort(effort?): call = .setEffort(thread: id, effort: effort)
            case let .access(access): call = .setAccess(thread: id, access: access)
            case let .mode(mode?): call = .setMode(thread: id, mode: mode)
            default: return
            }
            model.change(call, in: id)
        }
        .disabled(model.changing.contains(thread.id))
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
