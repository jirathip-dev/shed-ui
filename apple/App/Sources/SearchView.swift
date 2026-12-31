import ShedFFI
import SwiftUI

struct SearchView: View {
    let open: (Spot) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var typing = true

    private var found: [Thread] {
        let all = model.sections
        return model.query.isEmpty ? [] : all.open + all.working + all.snoozed + all.settled
    }

    private var hits: [Hit] { model.query.isEmpty ? [] : model.hits }

    private var places: [Stop] {
        model.query.isEmpty ? stops(settings: false) : findStops(query: model.query)
    }

    private var nothing: Bool { found.isEmpty && hits.isEmpty && places.isEmpty }

    var body: some View {
        @Bindable var model = model
        NavigationStack {
            List {
                if !found.isEmpty {
                    Section("Threads") {
                        ForEach(found, id: \.id) { thread in
                            row(.of(thread)) { ThreadRow(thread: thread, repos: model.repos(of: thread)) }
                        }
                    }
                }
                if !model.query.isEmpty, let text = model.moreThreads {
                    if nothing { ContentUnavailableView.search(text: model.query).listRowBackground(Color.clear) }
                    MoreThreads(text: text)
                }
                if !hits.isEmpty {
                    Section("In messages") {
                        ForEach(hits, id: \.thread) { hit in
                            Button {
                                model.goal = Goal(thread: hit.thread, item: hit.item)
                                open(.thread(hit.thread))
                            } label: {
                                HitRow(hit: hit)
                            }
                            .listRowBackground(Tone.card)
                        }
                    }
                }
                if !places.isEmpty {
                    Section("Go to") {
                        ForEach(places, id: \.place) { stop in
                            row(.page(stop.place)) { StopRow(stop: stop, found: !model.query.isEmpty) }
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .modifier(Graphite())
            .overlay {
                if nothing, model.moreThreads == nil { ContentUnavailableView.search(text: model.query) }
            }
            .task(id: model.query) { await model.seek() }
            .searchable(
                text: $model.query, isPresented: $typing, placement: .navigationBarDrawer(displayMode: .always), prompt: "Threads, messages and settings"
            )
            .navigationTitle("Search")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
        }
        .onChange(of: typing) { if !typing { dismiss() } }
        .onDisappear { model.query = "" }
    }

    private func row(_ spot: Spot, @ViewBuilder _ label: () -> some View) -> some View {
        Button { open(spot) } label: { label().frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect) }
            .foregroundStyle(Tone.fg)
            .listRowBackground(Tone.card)
    }
}

struct StopRow: View {
    let stop: Stop
    var found = false
    @Environment(Model.self) private var model

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(stop.name)
                if found, !stop.group.isEmpty { Text(stop.group).font(.caption).foregroundStyle(Tone.muted) }
                if let wrong = warningBelow(place: stop.place, warnings: model.snapshot?.warnings ?? []) {
                    Text(wrong).font(.caption).foregroundStyle(Tone.need)
                }
            }
        } icon: {
            Image(systemName: stop.glyph.symbol ?? "circle")
        }
    }
}
