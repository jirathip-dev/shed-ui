import ShedFFI
import SwiftUI

struct UseView: View {
    let thread: Thread
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    private var others: [Thread] {
        let all = model.snapshot?.threads.filter { $0.id != thread.id && $0.moved == nil && !$0.archived } ?? []
        let named = all.filter { query.isEmpty ? !$0.settled : $0.title.localizedCaseInsensitiveContains(query) }
        return named.sorted { $0.updated > $1.updated }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(others, id: \.id) { other in
                        Button { put(into: other) } label: {
                            ThreadRow(thread: other, project: model.project(of: other)).contentShape(.rect)
                        }
                        .foregroundStyle(Tone.fg)
                        .listRowBackground(Tone.card)
                    }
                } header: {
                    Text("Its link goes into the message there. Nothing is sent.").textCase(nil)
                }
            }
            .listStyle(.insetGrouped)
            .modifier(Graphite())
            .overlay { if others.isEmpty { ContentUnavailableView("No other thread", systemImage: "bubble.left") } }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Threads")
            .navigationTitle("Use “\(thread.title)” in")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
        }
    }

    private func put(into other: Thread) {
        let draft = model.drafts[other.id] ?? ""
        let gap = draft.isEmpty || draft.last?.isWhitespace == true ? "" : " "
        model.drafts[other.id] = draft + gap + threadLink(thread: thread) + " "
        dismiss()
        model.wanted = other.id
    }
}
