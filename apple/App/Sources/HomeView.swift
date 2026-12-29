import ShedFFI
import SwiftUI

struct HomeView: View {
    let open: (Spot) -> Void
    @Environment(Model.self) private var model
    @State private var held = Held()
    @State private var sure: Asked?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                if model.link != .online, model.snapshot != nil { LinkRow().font(.footnote) }
                if let home = model.snapshot?.home {
                    crown(home)
                    let left = tallyLeftOut(more: home.more)
                    part(nil, home.wrong, count: 0, more: left[0])
                    part("Now", home.now, count: home.count.now, more: left[1])
                    cards(home.cards)
                    part("Done today", home.done, count: home.count.done, more: left[2])
                } else if model.snapshot != nil {
                    ContentUnavailableView(
                        "Home needs a newer shed-ui on your computer", systemImage: "house", description: Text("Your threads are one tab away.")
                    )
                } else {
                    empty.frame(maxWidth: .infinity).padding(.top, 120)
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 24)
            .frame(maxWidth: 720)
            .frame(maxWidth: .infinity)
        }
        .background(Tone.bg)
        .safeAreaInset(edge: .bottom) { StrainPill { open(.page("diagnostics")) } }
        .refreshable { model.wake() }
        .navigationTitle("Home")
        .toolbarTitleDisplayMode(.inlineLarge)
        .modifier(HeldDialogs(held: $held))
        .confirmationDialog(
            sure?.action.confirm ?? "", isPresented: Binding { sure != nil } set: { if !$0 { sure = nil } }, titleVisibility: .visible,
            presenting: sure
        ) { asked in
            Button(asked.action.name, role: asked.action.tone == .bad ? .destructive : nil) { send(asked.action) }
        }
    }

    @ViewBuilder private var empty: some View {
        switch model.link {
        case .online, .connecting: ProgressView()
        case .offline:
            ContentUnavailableView {
                Label("Your computer cannot be reached", systemImage: "wifi.slash")
            } actions: {
                Button("Try again") { model.wake() }.buttonStyle(.bordered)
            }
        case .unpaired:
            ContentUnavailableView {
                Label("This device is no longer paired", systemImage: "lock")
            } actions: {
                Button("Pair again") { model.disconnect() }.buttonStyle(.bordered)
            }
        }
    }

    private func crown(_ home: Home) -> some View {
        VStack(spacing: 5) {
            Text(home.headline.text).font(.title2.bold()).multilineTextAlignment(.center)
            if let still = home.headline.still { Text(still).font(.subheadline.weight(.semibold)).foregroundStyle(Tone.fg) }
            TimelineView(.periodic(from: .now, by: 20)) { _ in Text(byline(home)).font(.footnote).foregroundStyle(Tone.muted) }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 14)
        .contentShape(.rect)
        .onTapGesture { if let thread = home.headline.thread { open(.thread(thread)) } }
        .contextMenu { buttons(home.headline.actions) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(home.headline.thread == nil ? .isHeader : [.isHeader, .isButton])
    }

    private func byline(_ home: Home) -> String {
        if let wrote = headlineWrote(headline: home.headline, now: now()) { return wrote }
        return model.link == .online ? homeCalm(home: home) ?? "Live" : "What was known last"
    }

    @ViewBuilder private func part(_ name: String?, _ entries: [Happening], count: UInt32, more: String?) -> some View {
        if !entries.isEmpty {
            VStack(alignment: .leading, spacing: 9) {
                if let name { title(name, count) }
                VStack(spacing: 0) {
                    ForEach(Array(entries.enumerated()), id: \.element.id) { at, entry in
                        if at > 0 { Divider().overlay(Tone.border).padding(.leading, 46) }
                        row(entry)
                    }
                }
                .modifier(Raised())
                if let more { Text(more).font(.footnote).foregroundStyle(Tone.muted).padding(.horizontal, 5) }
            }
        }
    }

    private func title(_ name: String, _ count: UInt32) -> some View {
        HStack {
            Text(name)
            Spacer()
            if count > 0 { Text("\(count)").monospacedDigit() }
        }
        .font(.footnote.weight(.semibold))
        .foregroundStyle(Tone.muted)
        .padding(.horizontal, 5)
        .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder private func row(_ entry: Happening) -> some View {
        let thread = model.raised.first { $0.id == entry.thread }
        let button = Button { go(entry) } label: { HappeningRow(entry: entry) }.buttonStyle(.plain)
        if let thread {
            button.modifier(Holding(thread: thread, held: $held, lead: entry.place.map { (leadsTo(entry: entry), $0) }))
        } else {
            button.contextMenu { buttons(entry.actions) }
        }
    }

    @ViewBuilder private func cards(_ cards: [Card]) -> some View {
        if !cards.isEmpty {
            VStack(alignment: .leading, spacing: 9) {
                title("Cards", 0)
                ForEach(cards, id: \.board.id) { card in
                    TileCard(board: card.board, about: card.about)
                        .contextMenu {
                            if model.snapshot?.threads.contains(where: { $0.id == card.board.thread }) == true {
                                Button("Open its thread", systemImage: "bubble.left") { open(.thread(card.board.thread)) }
                            }
                            buttons(card.actions)
                        }
                }
            }
        }
    }

    private func buttons(_ actions: [Action]) -> some View {
        ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
            Button(action.name, role: action.tone == .bad ? .destructive : nil) {
                if action.confirm == nil { send(action) } else { sure = Asked(action: action) }
            }
        }
    }

    private func go(_ entry: Happening) {
        if let thread = entry.thread {
            open(.thread(thread))
        } else if let place = entry.place {
            open(.page(place))
        } else if let link = safeLink(entry.link) {
            UIApplication.shared.open(link)
        }
    }

    private func send(_ action: Action) { model.tell(.page(.act(act: action.act, args: action.args))) }
}

struct HappeningRow: View {
    let entry: Happening

    private var urgent: Bool { entry.stand == .failed || entry.stand == .needsYou }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Image(systemName: entry.stand.symbol).foregroundStyle(entry.stand.color).frame(width: 22)
            VStack(alignment: .leading, spacing: 3) {
                name.font(.subheadline).foregroundStyle(Tone.fg)
                Text(words).font(.caption).foregroundStyle(Tone.muted).lineLimit(3)
                if !entry.why.isEmpty { Text(entry.why).font(.caption).foregroundStyle(Tone.muted).lineLimit(2) }
            }
            Spacer(minLength: 6)
            Age(then: entry.since).font(.caption).foregroundStyle(Tone.faint)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 11)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var name: Text {
        entry.project.isEmpty ? Text(entry.title) : Text("\(Text(entry.project).fontWeight(.semibold)) \(entry.title)")
    }

    private var words: AttributedString {
        var word = AttributedString(entry.word)
        if urgent { word.foregroundColor = entry.stand.color }
        let rest = [entry.line, entry.by.map { "by \($0)" } ?? ""].filter { !$0.isEmpty }
        return rest.isEmpty ? word : word + AttributedString(" · " + rest.joined(separator: " · "))
    }
}
