import Charts
import ShedFFI
import SwiftUI

struct Way {
    var place: (String) -> Void = { _ in }
    var thread: (String) -> Void = { _ in }
}

extension EnvironmentValues {
    @Entry var way = Way()
}

struct PageStack: View {
    let place: String
    let thread: (String) -> Void
    @State private var path: [String] = []

    var body: some View {
        NavigationStack(path: $path) {
            PageView(place: place)
                .navigationDestination(for: String.self) { PageView(place: $0) }
        }
        .environment(\.way, Way(place: { path.append($0) }, thread: thread))
    }
}

struct PageView: View {
    @State private var place: String
    @Environment(Model.self) private var model
    @Environment(\.way) private var way
    @Environment(\.openURL) private var openURL
    @State private var page: Sheet?
    @State private var why: String?
    @State private var asking: Asked?
    @State private var sure: Asked?
    @State private var busy = false
    @State private var turn = 0

    init(place: String) {
        _place = State(initialValue: place)
    }

    var body: some View {
        List {
            if let page {
                if !page.about.isEmpty || page.tabs.count > 1 || !page.actions.isEmpty { head(page) }
                ForEach(Array(Stretch.split(page.parts).enumerated()), id: \.offset) { _, stretch in
                    Section {
                        ForEach(Array(stretch.parts.enumerated()), id: \.offset) { PartView(part: $1, act: start) }
                    } header: {
                        if !stretch.title.isEmpty {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(stretch.title).font(.headline).foregroundStyle(Tone.fg)
                                if !stretch.about.isEmpty { Text(stretch.about).font(.caption) }
                            }
                            .textCase(nil)
                        }
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .overlay { if page == nil { waiting } }
        .overlay(alignment: .top) { if busy { ProgressView().padding(8).background(.bar, in: .capsule) } }
        .navigationTitle(page?.title ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        .task(id: Reading(place: place, turn: turn, online: model.link == .online)) { await follow() }
        .sheet(item: $asking) { asked in
            AskView(asked: asked, take: take).modifier(SheetTrouble())
        }
        .confirmationDialog(
            sure?.action.confirm ?? "",
            isPresented: Binding { sure != nil } set: { if !$0 { sure = nil } },
            titleVisibility: .visible,
            presenting: sure
        ) { asked in
            Button(asked.action.name, role: asked.action.tone == .bad ? .destructive : nil) { send(asked.action) }
        }
    }

    private struct Reading: Hashable {
        let place: String
        let turn: Int
        let online: Bool
    }

    @ViewBuilder private var waiting: some View {
        if let why {
            ContentUnavailableView {
                Label("Nothing to show", systemImage: "exclamationmark.triangle")
            } description: {
                Text(why)
            } actions: {
                Button("Try again") { turn += 1 }
            }
        } else {
            ProgressView()
        }
    }

    private func head(_ page: Sheet) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                if !page.about.isEmpty { Text(page.about).font(.subheadline.weight(.regular)).foregroundStyle(Tone.muted).padding(.horizontal, 16) }
                if page.tabs.count > 1 {
                    ScrollView(.horizontal) {
                        HStack(spacing: 6) {
                            ForEach(page.tabs, id: \.place) { tab in
                                Button(tab.name) { place = tab.place }
                                    .buttonStyle(.bordered)
                                    .buttonBorderShape(.capsule)
                                    .tint(tab.on ? Tone.primary : Tone.muted)
                                    .accessibilityAddTraits(tab.on ? .isSelected : [])
                            }
                        }
                    }
                    .scrollIndicators(.hidden)
                }
                if !page.actions.isEmpty {
                    ScrollView(.horizontal) {
                        HStack(spacing: 8) {
                            ForEach(Array(page.actions.enumerated()), id: \.offset) { _, action in
                                Button(action.name) { start(action) }
                                    .modifier(Prominent(on: action.tone == .good || action.tone == .info))
                                    .tint(action.tone == .bad ? Tone.bad : Tone.primary)
                            }
                        }
                    }
                    .scrollIndicators(.hidden)
                }
            }
            .font(.subheadline.weight(.medium))
            .disabled(busy)
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
    }

    private func follow() async {
        await load()
        while let page, page.refresh > 0, !Task.isCancelled {
            try? await Task.sleep(for: .seconds(page.refresh))
            if !Task.isCancelled { await load() }
        }
    }

    private func load() async {
        do {
            guard case let .page(read) = try await model.attempt(.page(.show(place: place))), !Task.isCancelled else { return }
            (page, why) = (read, nil)
        } catch {
            if !Task.isCancelled { why = model.message(error) }
        }
    }

    private func start(_ action: Action) {
        if !action.inputs.isEmpty {
            asking = Asked(action: action)
        } else if action.confirm != nil {
            sure = Asked(action: action)
        } else {
            send(action)
        }
    }

    private func send(_ action: Action) {
        busy = true
        Task {
            if case let .outcome(outcome)? = await model.ask(.page(.act(act: action.act, args: action.args))) { take(outcome) }
            busy = false
        }
    }

    private func take(_ outcome: Outcome) {
        if let link = safeLink(outcome.link) { openURL(link) }
        if let ask = outcome.ask {
            asking = Asked(action: ask, note: outcome.text)
        } else if let text = outcome.text {
            model.notice = text
        }
        if let thread = outcome.thread {
            way.thread(thread)
        } else if let next = outcome.place {
            way.place(next)
        } else {
            turn += 1
        }
    }
}

func safeLink(_ text: String?) -> URL? {
    text.flatMap(URL.init(string:)).flatMap { ["https", "http"].contains($0.scheme) ? $0 : nil }
}

struct Stretch {
    var title = ""
    var about = ""
    var parts: [Part] = []

    static func split(_ parts: [Part]) -> [Stretch] {
        var out: [Stretch] = [Stretch()]
        for part in parts {
            if case let .section(title, about) = part {
                out.append(Stretch(title: title, about: about))
            } else {
                out[out.count - 1].parts.append(part)
            }
        }
        return out.filter { !$0.parts.isEmpty || !$0.title.isEmpty }
    }
}

struct PartView: View {
    let part: Part
    let act: (Action) -> Void

    var body: some View {
        switch part {
        case .section: EmptyView()
        case let .fact(fact): FactView(fact: fact, act: act)
        case let .markdown(text): MessageView(text: text).padding(.vertical, 4)
        case let .code(text): CodeView(name: "text", code: text, copies: true).listRowInsets(EdgeInsets())
        case let .bars(title, bars): BarsView(title: title, bars: bars)
        case let .diff(text): PatchView(text: text)
        case let .empty(text): Text(text).font(.subheadline).foregroundStyle(Tone.muted).frame(maxWidth: .infinity)
        }
    }
}

struct PatchView: View {
    let text: String

    var body: some View {
        ForEach(Array(diffFiles(text: text).enumerated()), id: \.offset) { _, file in
            DisclosureGroup {
                if let note = file.note { Text(note).font(.caption).foregroundStyle(Tone.muted) }
                if !file.lines.isEmpty { DiffLines(path: file.path, lines: file.lines).listRowInsets(EdgeInsets()) }
            } label: {
                HStack {
                    Text(file.path).lineLimit(1).truncationMode(.head)
                    Spacer()
                    Text("+\(file.additions)").foregroundStyle(Tone.ok)
                    Text("-\(file.deletions)").foregroundStyle(Tone.bad)
                }
                .font(.footnote.weight(.medium))
            }
        }
    }
}

struct BarsView: View {
    let title: String
    let bars: [Bar]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title).font(.subheadline.weight(.medium))
            Chart(Array(bars.enumerated()), id: \.offset) { index, bar in
                BarMark(x: .value("Day", index), y: .value(title, bar.value))
                    .foregroundStyle(Tone.primary)
                    .cornerRadius(3)
                    .accessibilityLabel(bar.name)
                    .accessibilityValue(bar.label)
            }
            .chartXScale(domain: -0.5 ... Double(max(1, bars.count)) - 0.5)
            .chartXAxis {
                AxisMarks(values: bars.count > 1 ? [0, bars.count - 1] : [0]) { mark in
                    AxisValueLabel(anchor: mark.index == 0 ? .topLeading : .topTrailing) {
                        if let index = mark.as(Int.self), bars.indices.contains(index) { Text(bars[index].name) }
                    }
                }
            }
            .frame(height: 150)
        }
        .padding(.vertical, 6)
    }
}

struct FactView: View {
    let fact: Fact
    let act: (Action) -> Void
    @Environment(\.way) private var way
    @Environment(\.openURL) private var openURL

    private var leads: Bool { fact.place != nil || fact.thread != nil || safeLink(fact.link) != nil }

    var body: some View {
        HStack(spacing: 10) {
            if leads {
                Button(action: go) { words }.buttonStyle(.plain)
            } else {
                words
            }
            if fact.actions.count == 1, let only = fact.actions.first {
                Button(only.name) { act(only) }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .tint(only.tone == .bad ? Tone.bad : Tone.primary)
            } else if !fact.actions.isEmpty {
                Menu("More", systemImage: "ellipsis") {
                    ForEach(Array(fact.actions.enumerated()), id: \.offset) { _, action in
                        Button(action.name, role: action.tone == .bad ? .destructive : nil) { act(action) }
                    }
                }
                .labelStyle(.iconOnly)
                .frame(minWidth: 32, minHeight: 32)
                .contentShape(.rect)
            }
        }
    }

    private var words: some View {
        HStack(spacing: 12) {
            if let symbol = fact.glyph.symbol {
                Image(systemName: symbol).foregroundStyle(fact.tone.color ?? Tone.muted).frame(width: 22)
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(fact.title).foregroundStyle(Tone.fg)
                if !fact.tags.isEmpty {
                    HStack(spacing: 5) {
                        ForEach(Array(fact.tags.prefix(4).enumerated()), id: \.offset) { _, tag in TagView(tag: tag) }
                    }
                }
                if !fact.about.isEmpty { Text(fact.about).font(.caption).foregroundStyle(Tone.muted) }
                if let meter = fact.meter {
                    ProgressView(value: Double(min(meter, 100)), total: 100).tint(fact.tone.color ?? Tone.primary)
                }
            }
            Spacer(minLength: 4)
            if !fact.side.isEmpty {
                Text(fact.side).font(.caption).foregroundStyle(Tone.faint).multilineTextAlignment(.trailing).lineLimit(3)
            }
            if leads {
                let out = fact.place == nil && fact.thread == nil
                Image(systemName: out ? "arrow.up.right" : "chevron.right").imageScale(.small).foregroundStyle(Tone.faint)
            }
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private func go() {
        if let place = fact.place {
            way.place(place)
        } else if let thread = fact.thread {
            way.thread(thread)
        } else if let link = safeLink(fact.link) {
            openURL(link)
        }
    }
}

struct TagView: View {
    let tag: ShedFFI.Tag

    var body: some View {
        let color = tag.tone.color ?? Tone.muted
        Text(tag.text)
            .font(.caption2.weight(.medium))
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .foregroundStyle(color)
            .background(color.opacity(0.14), in: .rect(cornerRadius: 5))
    }
}

extension ShedFFI.Tone {
    var color: Color? {
        switch self {
        case .plain: nil
        case .good: Tone.ok
        case .warn: Tone.warn
        case .bad: Tone.bad
        case .info: Tone.info
        }
    }
}

extension Glyph {
    var symbol: String? {
        switch self {
        case .none: nil
        case .agent: "sparkle"
        case .alert: "exclamationmark.triangle"
        case .archive: "archivebox"
        case .branch: "arrow.triangle.branch"
        case .chart: "chart.bar"
        case .chat: "bubble.left"
        case .check: "checkmark"
        case .clock: "clock"
        case .flow: "point.topleft.down.to.point.bottomright.curvepath"
        case .folder: "folder"
        case .gear: "gearshape"
        case .issue: "smallcircle.filled.circle"
        case .key: "key"
        case .machine: "desktopcomputer"
        case .person: "person"
        case .phone: "iphone"
        case .pull: "arrow.triangle.pull"
        case .terminal: "terminal"
        case .tree: "square.stack.3d.up"
        }
    }
}
