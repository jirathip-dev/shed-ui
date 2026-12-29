import ShedFFI
import SwiftUI

struct TeamRow: View {
    let team: Team
    let open: () -> Void

    @Environment(\.dynamicTypeSize) private var size

    private var title: some View { Text(team.running.count == 1 ? team.running[0].title : "Agents") }

    private var state: some View {
        Text(asks ? "Needs your answer" : team.count).foregroundStyle(asks ? Tone.need : Tone.muted)
    }

    private var asks: Bool { team.running.contains { $0.stand == .needsYou } }

    var body: some View {
        if !team.running.isEmpty || !team.offers.isEmpty {
            Button(action: open) {
                HStack(spacing: 8) {
                    Image(systemName: "person.2")
                    if size.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 2) {
                            title
                            state
                        }
                        Spacer(minLength: 0)
                    } else {
                        title.lineLimit(1)
                        Spacer()
                        state.fixedSize()
                    }
                    Image(systemName: "chevron.right").imageScale(.small)
                }
                .font(.caption)
                .foregroundStyle(Tone.muted)
                .padding(.horizontal, 4)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint("Shows the agents that work for this thread")
        }
    }
}

struct TeamView: View {
    let thread: String
    let place: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var earlier = false
    @State private var sure: Asked?

    var body: some View {
        let team = model.team(of: thread)
        NavigationStack {
            List {
                if !team.running.isEmpty || !team.offers.isEmpty {
                    Section {
                        ForEach(team.running, id: \.id, content: row)
                        ForEach(Array(team.offers.enumerated()), id: \.offset) { _, offer in
                            Button(offer.name) { act(offer) }
                        }
                    } header: {
                        Text(team.count).textCase(nil)
                    }
                }
                if !team.previous.isEmpty {
                    Section {
                        DisclosureGroup("Previous agents (\(team.previous.count))", isExpanded: $earlier) {
                            ForEach(team.previous, id: \.id, content: row)
                        }
                    }
                }
            }
            .modifier(Graphite())
            .overlay {
                if team.running.isEmpty, team.previous.isEmpty { ContentUnavailableView("No agent works for this thread", systemImage: "person.2") }
            }
            .navigationTitle("Agents")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
            .onAppear { earlier = team.running.isEmpty }
            .modifier(Sure(asked: $sure))
        }
        .presentationDetents([.medium, .large])
    }

    private func row(_ worker: Worker) -> some View {
        Button { go(worker) } label: { WorkerRow(worker: worker) }.buttonStyle(.plain)
    }

    private func go(_ worker: Worker) {
        if let thread = worker.thread {
            dismiss()
            model.wanted = thread
        } else if let page = worker.place {
            place(page)
        } else {
            model.notice = "That agent cannot be opened from here now"
        }
    }

    private func act(_ offer: Action) {
        if offer.confirm == nil { model.tell(.page(.act(act: offer.act, args: offer.args))) } else { sure = Asked(action: offer) }
    }
}

struct WorkerRow: View {
    let worker: Worker

    private var color: Color { worker.lost ? Tone.faint : worker.stand.color }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 11) {
            Image(systemName: worker.stand.symbol).foregroundStyle(color).frame(width: 20)
            VStack(alignment: .leading, spacing: 2) {
                Text(worker.title).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 6) {
                        Text(worker.who).fixedSize()
                        Spacer(minLength: 6)
                        state.fixedSize()
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(worker.who)
                        state
                    }
                }
                .foregroundStyle(Tone.muted)
                if let note = worker.note { Text(note).foregroundStyle(worker.stand == .needsYou && !worker.lost ? Tone.need : Tone.muted) }
            }
            .font(.caption)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var state: some View {
        HStack(spacing: 4) {
            Text(worker.word).foregroundStyle(color)
            Age(then: worker.since)
        }
    }
}
