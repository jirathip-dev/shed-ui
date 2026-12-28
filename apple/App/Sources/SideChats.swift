import ShedFFI
import SwiftUI

struct Side: Identifiable {
    let id = UUID()
    let thread: String
    var text = ""
}

struct SideChats: View {
    let thread: Thread
    @Environment(Model.self) private var model

    var body: some View {
        if let parent = model.snapshot?.threads.first(where: { $0.id == thread.parent }) {
            row(thread.task ? "Works for \(parent.title)" : "Side chat of \(parent.title)", symbol: "chevron.left", state: nil) { model.wanted = parent.id }
        }
        let all = model.asides(of: thread.id)
        ForEach(all.prefix(3), id: \.id) { side in
            row(side.title, symbol: side.task ? "person.2" : "bubble.left", state: side) { model.wanted = side.id }
        }
        if all.count > 3 {
            Menu("\(all.count - 3) more beside this") {
                ForEach(all.dropFirst(3), id: \.id) { side in Button(side.title) { model.wanted = side.id } }
            }
            .font(.caption)
        }
    }

    private func row(_ title: String, symbol: String, state: Thread?, open: @escaping () -> Void) -> some View {
        Button(action: open) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                Text(title).lineLimit(1)
                Spacer()
                if let state, state.status == .approval {
                    Text("Needs your answer").foregroundStyle(Tone.need)
                } else if let state, state.status.busy {
                    ProgressView().controlSize(.mini)
                } else if state?.unread == true {
                    Circle().fill(Tone.primary).frame(width: 7, height: 7)
                }
            }
            .font(.caption)
            .foregroundStyle(Tone.muted)
            .padding(.horizontal, 4)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

struct SideForm: View {
    let side: Side
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var busy = false
    @FocusState private var typing: Bool

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Ask a side question", text: $text, axis: .vertical).lineLimit(3 ... 12).focused($typing)
                } footer: {
                    Text("It knows the conversation and works in the same folder, without adding to the thread.")
                }
            }
            .modifier(Graphite())
            .navigationTitle("Side chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Ask") { Task { await start() } }
                        .disabled(busy || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .onAppear { (text, typing) = (side.text, true) }
        .presentationDetents([.medium, .large])
        .modifier(SheetTrouble())
    }

    private func start() async {
        busy = true
        if await model.aside(of: side.thread, asking: text) { dismiss() }
        busy = false
    }
}

extension Model {
    func aside(of thread: String, asking text: String) async -> Bool {
        let start = StartThread(
            project: nil, text: text, agent: "", model: nil, effort: nil, access: .ask, mode: nil, worktree: false,
            base: nil, files: [], beside: thread, group: nil, also: [], repos: nil, on: nil
        )
        guard case let .thread(side)? = await ask(.thread(.start(start))) else { return false }
        wanted = side.id
        return true
    }

    func fork(_ thread: String, at item: UInt64?) async {
        if case let .thread(fork)? = await ask(.thread(.fork(thread: thread, item: item))) { wanted = fork.id }
    }

    func quote(_ text: String, in thread: String) {
        let draft = drafts[thread] ?? ""
        drafts[thread] = draft + (draft.isEmpty || draft.hasSuffix("\n\n") ? "" : "\n\n") + quoted(text: text)
    }
}
