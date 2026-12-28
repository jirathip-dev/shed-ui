import SwiftUI
import WidgetKit

@main
struct Widgets: WidgetBundle {
    var body: some Widget {
        ActivityWidget()
        LimitsWidget()
        EffortWidget()
        TileWidget()
    }
}

nonisolated struct Moment: TimelineEntry {
    let date: Date
    let glance: Glance?

    var stale: Bool { glance.map { date.timeIntervalSince($0.read) >= Glance.fresh } ?? false }
}

nonisolated struct Moments: TimelineProvider {
    private static var sample: Glance {
        let line = { (id: String, title: String, state: Glance.State) in
            Glance.Line(id: id, title: title, project: "Project", state: state, since: .now)
        }
        return Glance(
            lines: [line("1", "Fix the sign-in page", .asking), line("2", "Write the tests", .working), line("3", "Update the guide", .done)],
            meters: [.init(name: "Claude", about: "5h", percent: 40), .init(name: "Codex", about: "7d", percent: 75)]
        )
    }

    func placeholder(in _: Context) -> Moment { Moment(date: .now, glance: Self.sample) }

    func getSnapshot(in context: Context, completion: @escaping @Sendable (Moment) -> Void) {
        completion(Moment(date: .now, glance: Glance.load() ?? (context.isPreview ? Self.sample : nil)))
    }

    func getTimeline(in _: Context, completion: @escaping @Sendable (Timeline<Moment>) -> Void) {
        let glance = Glance.load()
        var entries = [Moment(date: .now, glance: glance)]
        if let old = glance?.read.addingTimeInterval(Glance.fresh), old > .now { entries.append(Moment(date: old, glance: glance)) }
        completion(Timeline(entries: entries, policy: .never))
    }
}

struct ActivityWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "activity", provider: Moments()) { ActivityFace(moment: $0) }
            .configurationDisplayName("Agent activity")
            .description("What your agents work on and what waits for you.")
            .supportedFamilies([
                .systemSmall, .systemMedium, .systemLarge, .accessoryCircular, .accessoryRectangular, .accessoryInline,
            ])
    }
}

struct LimitsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "limits", provider: Moments()) { LimitsFace(moment: $0) }
            .configurationDisplayName("Subscription usage")
            .description("How much of each subscription is used.")
            .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular])
    }
}

struct LineRow: View {
    let line: Glance.Line
    var stale = false
    var live = false

    var body: some View {
        let line = live && !stale ? line : line.steady
        HStack(spacing: 8) {
            Image(systemName: line.symbol).foregroundStyle(stale ? Tone.faint : line.tone).accessibilityLabel(line.name)
            VStack(alignment: .leading, spacing: 1) {
                Text(line.title).font(.footnote.weight(.medium)).lineLimit(1).privacySensitive()
                Text(line.doing == nil ? line.project : "\(line.name) · \(line.project)").font(.caption2).foregroundStyle(.secondary).lineLimit(1).privacySensitive()
            }
            Spacer(minLength: 4)
            if line.state.busy, !stale {
                Text(line.from, style: .timer).font(.caption2.monospacedDigit()).foregroundStyle(.secondary)
                    .multilineTextAlignment(.trailing).frame(maxWidth: 52, alignment: .trailing)
            }
        }
    }
}

struct Foot: View {
    let moment: Moment

    var body: some View {
        if moment.stale, let glance = moment.glance {
            Text("Last heard \(glance.read, format: .dateTime.hour().minute())").font(.caption2).foregroundStyle(.secondary)
        }
    }
}

struct ActivityFace: View {
    let moment: Moment
    @Environment(\.widgetFamily) private var family

    private var news: [Glance.Line] { moment.glance?.news ?? [] }
    private var asking: Int { news.count { $0.state == .asking } }
    private var working: Int { news.count { $0.state == .working } }

    private var summary: String {
        if moment.glance == nil { return "Not paired" }
        if asking > 0 { return asking == 1 ? "1 needs you" : "\(asking) need you" }
        return working > 0 ? "\(working) working" : "All quiet"
    }

    var body: some View {
        content.containerBackground(for: .widget) { Tone.card }
    }

    @ViewBuilder private var content: some View {
        switch family {
        case .accessoryInline: Label(summary, systemImage: asking > 0 ? "exclamationmark.bubble" : "terminal")
        case .accessoryCircular:
            VStack(spacing: 0) {
                Image(systemName: asking > 0 ? "exclamationmark.bubble" : "terminal")
                Text("\(asking > 0 ? asking : working)").font(.title3.weight(.semibold))
            }
            .accessibilityElement()
            .accessibilityLabel(summary)
        case .accessoryRectangular:
            VStack(alignment: .leading) {
                Text(summary).font(.headline)
                if let first = news.first { Text(first.title).lineLimit(1).privacySensitive() }
                Foot(moment: moment)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .widgetURL(news.first?.link)
        case .systemSmall:
            VStack(alignment: .leading, spacing: 6) {
                Text(summary).font(.headline)
                if let first = news.first {
                    Text(first.title).font(.footnote).foregroundStyle(.secondary).lineLimit(3).privacySensitive()
                }
                Spacer(minLength: 0)
                Foot(moment: moment)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .widgetURL(news.first?.link)
        default: list
        }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text(summary).font(.headline)
                Spacer()
                Foot(moment: moment)
                if let start = Glance.start {
                    Link(destination: start) { Image(systemName: "square.and.pencil") }.accessibilityLabel("New thread")
                }
            }
            ForEach(news.prefix(family == .systemLarge ? 8 : 3)) { line in
                Link(destination: line.link) { LineRow(line: line, stale: moment.stale) }
            }
            Spacer(minLength: 0)
        }
    }
}

struct LimitsFace: View {
    let moment: Moment
    @Environment(\.widgetFamily) private var family

    var body: some View {
        let meters = (moment.glance?.meters ?? []).sorted { $0.percent > $1.percent }
        VStack(alignment: .leading, spacing: 7) {
            if meters.isEmpty { Text("No subscription reports its usage").font(.footnote).foregroundStyle(.secondary) }
            ForEach(meters.prefix(family == .accessoryRectangular ? 2 : 4), id: \.self) { meter in
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text(meter.name).lineLimit(1).privacySensitive()
                        Spacer(minLength: 2)
                        Text("\(meter.percent)%").monospacedDigit()
                    }
                    .font(.caption.weight(.medium))
                    ProgressView(value: Double(min(100, meter.percent)), total: 100)
                        .tint(meter.percent < 70 ? Tone.ok : meter.percent < 90 ? Tone.info : Tone.bad)
                    if family == .systemMedium { Text(meter.about).font(.caption2).foregroundStyle(.secondary).lineLimit(1) }
                }
            }
            if family != .accessoryRectangular { Spacer(minLength: 0) }
            if let read = moment.glance?.read, family != .accessoryRectangular {
                Text("As of \(read, format: .dateTime.hour().minute())").font(.caption2).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .containerBackground(for: .widget) { Tone.card }
    }
}

extension Glance.Deed {
    var name: String { rawValue.capitalized }

    var symbol: String {
        switch self {
        case .working: "circle.dotted"
        case .reading: "book"
        case .writing: "chevron.left.forwardslash.chevron.right"
        case .testing: "checklist"
        case .reviewing: "eye"
        }
    }

    var tone: Color {
        switch self {
        case .working, .reading, .writing: Tone.info
        case .testing: Tone.check
        case .reviewing: Tone.review
        }
    }
}

extension Glance.Line {
    var name: String { doing?.deed.name ?? state.name }
    var symbol: String { doing?.deed.symbol ?? state.symbol }
    var tone: Color { doing?.deed.tone ?? state.tone }
    var from: Date { doing?.since ?? since }
}

extension Glance.State {
    var name: String {
        switch self {
        case .working: "Working"
        case .asking: "Needs an answer"
        case .failed: "Failed"
        case .done: "Finished"
        case .quiet: "Quiet"
        }
    }

    var symbol: String {
        switch self {
        case .working: "circle.dotted"
        case .asking: "exclamationmark.bubble.fill"
        case .failed: "xmark.octagon.fill"
        case .done: "checkmark.circle.fill"
        case .quiet: "circle"
        }
    }

    var tone: Color {
        switch self {
        case .working: Tone.info
        case .asking: Tone.need
        case .failed: Tone.bad
        case .done: Tone.ok
        case .quiet: Tone.faint
        }
    }
}
