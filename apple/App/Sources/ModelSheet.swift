import ShedFFI
import SwiftUI

enum ModelPick {
    case model(agent: String, model: String?)
    case effort(String?)
    case access(Access)
    case mode(String?)
}

/// Which agent works, with which model, and what it may do. In a thread another agent goes on with the conversation.
struct ModelSheet: View {
    let now: Defaults
    let modes: [Named]
    let mode: String?
    let goesOn: Bool
    var also: (count: Int, open: () -> Void)?
    let take: (ModelPick) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dynamicTypeSize) private var size
    @AppStorage("starred") private var kept = ""
    @State private var tab: Tab?
    @State private var query = ""
    @State private var whole = false

    private enum Tab: Equatable {
        case favourites
        case agent(String)
    }

    private struct Favourite: Hashable, Codable {
        let agent: String
        let model: String?
    }

    private static let few = 6

    private struct Offer: Identifiable {
        let agent: String
        let model: String?
        let name: String
        var id: Favourite { Favourite(agent: agent, model: model) }
    }

    private var agents: [String] {
        var ids = model.snapshot?.agents.filter(\.installed).map(\.id) ?? []
        if let current = now.agent, !ids.contains(current) { ids.append(current) }
        return ids
    }

    private var shown: Tab { tab ?? (now.agent ?? agents.first).map(Tab.agent) ?? .favourites }

    private var starred: [Favourite] {
        (try? JSONDecoder().decode([Favourite].self, from: Data(kept.utf8))) ?? []
    }

    var body: some View {
        HStack(spacing: 0) {
            column
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    models
                    if query.isEmpty, shown == now.agent.map(Tab.agent) || shown == .favourites { options }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 20)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { finder }
        .background(Tone.bg)
        .presentationDetents([.fraction(0.75), .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(Tone.bg)
        .modifier(SheetTrouble())
        .onChange(of: shown) { whole = false }
    }

    private var column: some View {
        ScrollView {
            VStack(spacing: 8) {
                side(.favourites, "Favourites") { Image(systemName: "star.fill").imageScale(.medium).foregroundStyle(Tone.muted) }
                ForEach(agents, id: \.self) { agent in
                    side(.agent(agent), agentName(id: agent)) { AgentMark(agent: agent, size: 28) }
                }
            }
            .padding(.vertical, 20)
        }
        .scrollIndicators(.hidden)
        .frame(width: 64)
    }

    private func side(_ id: Tab, _ name: String, @ViewBuilder face: () -> some View) -> some View {
        let on = shown == id && query.isEmpty
        return Button { (tab, query) = (id, "") } label: {
            face()
                .frame(width: 48, height: 48)
                .background(on ? Tone.message : .clear, in: .rect(cornerRadius: 12))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    @ViewBuilder private var models: some View {
        if !query.isEmpty {
            let found = agents.flatMap(offers).filter { "\(agentName(id: $0.agent)) \($0.name)".localizedCaseInsensitiveContains(query) }
            if found.isEmpty { empty("No model has that name") }
            groups(found)
        } else if shown == .favourites {
            let saved = starred
            let all = agents.flatMap(offers).filter { saved.contains($0.id) }
            if all.isEmpty { empty("Tap the star of a model to keep it here") }
            groups(all)
        } else if case let .agent(agent) = shown {
            let all = offers(agent)
            let first = whole ? all : all.enumerated().filter { $0.offset < Self.few || chosen($0.element) }.map(\.element)
            VStack(alignment: .leading, spacing: 2) {
                group(agent, first)
                if model.agent(agent)?.models.isEmpty == true { empty("Models show after the first turn") }
                if first.count < all.count {
                    Button("Show more") { whole = true }
                        .foregroundStyle(Tone.muted)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 44)
                }
            }
        }
    }

    private func groups(_ all: [Offer]) -> some View {
        ForEach(agents, id: \.self) { agent in
            let matches = all.filter { $0.agent == agent }
            if !matches.isEmpty { group(agent, matches) }
        }
    }

    private func offers(_ id: String) -> [Offer] {
        var rows: [Offer] = []
        if let agent = model.agent(id), agent.installed || goesOn && id == now.agent {
            if !goesOn || id != now.agent {
                rows.append(Offer(agent: id, model: nil, name: "Default model"))
            }
            rows += agent.models.map { Offer(agent: id, model: $0.id, name: $0.name) }
        }
        if id == now.agent, !rows.contains(where: chosen) {
            rows.insert(Offer(agent: id, model: now.model, name: model.modelName(id, now.model)), at: 0)
        }
        return rows
    }

    private func chosen(_ offer: Offer) -> Bool { offer.agent == now.agent && offer.model == now.model }

    private func empty(_ text: String) -> some View {
        Text(text).font(.subheadline).foregroundStyle(Tone.muted).padding(.horizontal, 12).frame(minHeight: 44)
    }

    private func group(_ agent: String, _ offers: [Offer]) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(goesOn && agent != now.agent ? "Go on with \(agentName(id: agent))" : agentName(id: agent))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Tone.muted)
                .padding(.horizontal, 12)
                .padding(.bottom, 4)
                .accessibilityAddTraits(.isHeader)
            let starred = starred
            ForEach(offers) { row($0, starred) }
        }
    }

    private func row(_ offer: Offer, _ starred: [Favourite]) -> some View {
        let (on, star) = (chosen(offer), starred.contains(offer.id))
        let agent = !query.isEmpty || shown == .favourites ? agentName(id: offer.agent) : ""
        let usual = offer.model != nil && model.snapshot?.defaults.agent == offer.agent && model.snapshot?.defaults.model == offer.model
        return HStack(spacing: 4) {
            Button { if !on { take(.model(agent: offer.agent, model: offer.model)) } } label: {
                HStack(spacing: 8) {
                    let layout = size.isAccessibilitySize
                        ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2)) : AnyLayout(HStackLayout(spacing: 8))
                    layout {
                        Text(offer.name).fontWeight(on ? .semibold : .regular).multilineTextAlignment(.leading)
                        if usual {
                            Text("Default")
                                .font(.caption2.weight(.medium))
                                .foregroundStyle(Tone.muted)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(Tone.message, in: .rect(cornerRadius: 5))
                        }
                    }
                    Spacer(minLength: 0)
                    if on { Image(systemName: "checkmark").fontWeight(.semibold) }
                }
                .foregroundStyle(Tone.fg)
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .accessibilityAddTraits(on ? .isSelected : [])
            .accessibilityValue(agent)
            Button(star ? "Remove \(offer.name) from the favourites" : "Add \(offer.name) to the favourites", systemImage: star ? "star.fill" : "star") {
                let next = star ? starred.filter { $0 != offer.id } : starred + [offer.id]
                if let data = try? JSONEncoder().encode(next) { kept = String(decoding: data, as: UTF8.self) }
            }
            .labelStyle(Reachable())
            .accessibilityValue(agent)
            .foregroundStyle(star ? Tone.fg : Tone.faint)
        }
        .buttonStyle(.plain)
        .padding(.leading, 12)
        .padding(.trailing, 4)
        .background(on ? Tone.card : .clear, in: .rect(cornerRadius: 12))
    }

    private var options: some View {
        let efforts = model.agent(now.agent)?.efforts ?? []
        return VStack(alignment: .leading, spacing: 8) {
            Text("Options")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Tone.muted)
                .padding(.horizontal, 12)
                .accessibilityAddTraits(.isHeader)
            VStack(spacing: 0) {
                if !efforts.isEmpty {
                    let own = goesOn && now.effort != nil ? [] : [Named(id: "", name: effortName(nil))]
                    option("Reasoning", effortName(now.effort), own + efforts.map { Named(id: $0, name: $0) }, now.effort ?? "") {
                        take(.effort($0.isEmpty ? nil : $0))
                    }
                    Divider().padding(.leading, 12)
                }
                option("Access", now.access == .full ? "Full access" : "Ask first", Self.levels, now.access == .full ? "full" : "ask") {
                    take(.access($0 == "full" ? .full : .ask))
                }
                if modes.count > 1 {
                    Divider().padding(.leading, 12)
                    let own = goesOn ? [] : [Named(id: "", name: "By the access")]
                    option("Mode", modes.first { $0.id == mode }?.name ?? (goesOn ? "Not known yet" : "By the access"), own + modes, mode ?? "") {
                        take(.mode($0.isEmpty ? nil : $0))
                    }
                }
                if let also {
                    Divider().padding(.leading, 12)
                    Button(action: also.open) {
                        line("Also ask other models", also.count == 0 ? "" : "\(also.count)", "chevron.right")
                    }
                    .buttonStyle(.plain)
                }
            }
            .background(Tone.card, in: .rect(cornerRadius: 12))
        }
    }

    private static let levels = [
        Named(id: "ask", name: "Ask before commands and edits"),
        Named(id: "full", name: "Full access: never ask"),
    ]

    private func option(_ name: String, _ value: String, _ all: [Named], _ chosen: String, choose: @escaping (String) -> Void) -> some View {
        Menu {
            Picker(name, selection: Binding { chosen } set: { choose($0) }) {
                ForEach(all, id: \.id) { Text($0.name).tag($0.id) }
            }
        } label: {
            line(name, value, "chevron.up.chevron.down")
        }
        .menuOrder(.fixed)
        .accessibilityLabel(name)
        .accessibilityValue(value)
    }

    private func line(_ name: String, _ value: String, _ symbol: String) -> some View {
        let layout = size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2)) : AnyLayout(HStackLayout(spacing: 8))
        return layout {
            Text(name).foregroundStyle(Tone.fg)
            if !size.isAccessibilitySize { Spacer(minLength: 0) }
            HStack(spacing: 6) {
                Text(value)
                Image(systemName: symbol).imageScale(.small)
            }
            .foregroundStyle(Tone.muted)
        }
        .multilineTextAlignment(.leading)
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, minHeight: 46, alignment: .leading)
        .contentShape(.rect)
    }

    private var finder: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(Tone.muted)
            TextField("Find a model", text: $query)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .submitLabel(.done)
            if !query.isEmpty {
                Button("Clear", systemImage: "xmark.circle.fill") { query = "" }.labelStyle(.iconOnly).foregroundStyle(Tone.faint)
            }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
        .modifier(Raised(round: 22))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Tone.bg)
    }
}

func effortName(_ effort: String?) -> String {
    effort.flatMap { $0 == "default" ? nil : $0 } ?? "Default effort"
}
