import AppIntents
import SwiftUI
import WidgetKit

nonisolated struct Chosen: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Widget"
    static let defaultQuery = Choices()
    let id: String
    let title: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(title)") }
}

nonisolated struct Choices: EntityQuery {
    private var all: [Chosen] { Tile.all().map { Chosen(id: $0.id, title: $0.title) } }

    func entities(for ids: [String]) async throws -> [Chosen] { all.filter { ids.contains($0.id) } }
    func suggestedEntities() async throws -> [Chosen] { all }
    func defaultResult() async -> Chosen? { all.count == 1 ? all.first : nil }
}

struct Choose: WidgetConfigurationIntent {
    static let title: LocalizedStringResource = "Choose a widget"
    @Parameter(title: "Widget") var tile: Chosen?
}

struct Press: AppIntent {
    static let title: LocalizedStringResource = "Change a widget"
    static let isDiscoverable = false
    @Parameter(title: "Widget") var tile: String
    @Parameter(title: "Part") var at: Int
    @Parameter(title: "Name") var name: String
    @Parameter(title: "On") var on: Bool?
    @Parameter(title: "By") var by: Int?

    init() {}

    init(tile: String, at: Int, name: String, tap: Tap) {
        (self.tile, self.at, self.name) = (tile, at, name)
        switch tap {
        case let .tick(on): self.on = on
        case let .add(by): self.by = Int(by)
        case .push: break
        }
    }

    func perform() async throws -> some IntentResult {
        let tap: Tap? = on.map { .tick($0) } ?? by.map { .add(Int32(clamping: $0)) }
        if let tap { try Tile.press(Tile.Pressed(tile: tile, at: at, name: name, tap: tap)) }
        return .result()
    }
}

nonisolated struct TileMoment: TimelineEntry {
    let date = Date.now
    let tile: Tile?
    let gone: Bool
}

nonisolated struct TileMoments: AppIntentTimelineProvider {
    private static let sample = Tile(id: "", title: "Release", thread: "", planks: [
        .text("2 of 3 checks pass", big: true, mood: .good), .gauge("Milestone", percent: 75, about: "6 of 8", mood: .plain),
        .check("Write the notes", on: true), .check("Tag the version", on: false),
    ])

    private func find(_ choice: Choose) -> TileMoment {
        TileMoment(tile: Tile.all().first { $0.id == choice.tile?.id }, gone: choice.tile != nil)
    }

    func placeholder(in _: Context) -> TileMoment { TileMoment(tile: Self.sample, gone: false) }

    func snapshot(for choice: Choose, in context: Context) async -> TileMoment {
        let found = find(choice)
        return found.tile == nil && context.isPreview ? TileMoment(tile: Self.sample, gone: false) : found
    }

    func timeline(for choice: Choose, in _: Context) async -> Timeline<TileMoment> { Timeline(entries: [find(choice)], policy: .never) }
}

struct TileWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "tile", intent: Choose.self, provider: TileMoments()) { TileView(moment: $0) }
            .configurationDisplayName("Made by an agent")
            .description("A widget one of your agents made for you.")
            .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

private struct TileView: View {
    let moment: TileMoment
    @Environment(\.widgetFamily) private var family

    private var room: Int {
        switch family {
        case .systemSmall: 3
        case .systemMedium: 4
        default: 10
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            if let tile = moment.tile {
                Text(tile.title).font(.caption.weight(.semibold)).foregroundStyle(.secondary).lineLimit(1).privacySensitive()
                TileFace(tile: tile, room: room) { at, name, tap, label in
                    if tap != .push {
                        Button(intent: Press(tile: tile.id, at: at, name: tile.planks[at].name, tap: tap)) { label }
                            .buttonStyle(.plain).accessibilityLabel(name)
                    } else if let link = tile.link(at) {
                        Link(destination: link) { label }
                    } else {
                        label
                    }
                }
            } else {
                Text(moment.gone ? "This widget was deleted" : "Touch and hold, then Edit Widget to choose one")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .widgetURL(moment.tile?.link)
        .containerBackground(for: .widget) { Tone.card }
    }
}
