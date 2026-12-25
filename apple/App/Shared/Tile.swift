import SwiftUI

nonisolated enum Tap: Codable, Hashable {
    case tick(Bool)
    case add(Int32)
    case push
}

nonisolated struct Tile: Codable, Hashable, Identifiable {
    enum Mood: String, Codable {
        case plain, good, warn, bad, info
    }

    enum Plank: Codable, Hashable {
        case text(String, big: Bool, mood: Mood)
        case fact(String, value: String, mood: Mood)
        case gauge(String, percent: Int, about: String, mood: Mood)
        case check(String, on: Bool)
        case count(String, count: Int64)
        case button(String, open: String?)

        var name: String {
            switch self {
            case let .text(name, _, _), let .fact(name, _, _), let .gauge(name, _, _, _), let .check(name, _), let .count(name, _),
                 let .button(name, _): name
            }
        }

        func tapped(_ tap: Tap) -> Plank {
            switch (self, tap) {
            case let (.check(name, _), .tick(on)): .check(name, on: on)
            case let (.count(name, count), .add(by)): .count(name, count: count + Int64(by))
            default: self
            }
        }
    }

    struct Pressed: Codable, Hashable, Identifiable {
        var id = UUID()
        let tile: String
        let at: Int
        let name: String
        let tap: Tap
    }

    let id: String
    let title: String
    let thread: String
    var planks: [Plank]

    var link: URL { URL(string: "shed-ui://thread")!.appending(path: thread) }

    func link(_ at: Int) -> URL? {
        guard planks.indices.contains(at) else { return nil }
        return URL(string: "shed-ui://widget")!.appending(path: id).appending(path: "\(at)").appending(path: planks[at].name)
    }

    private static var file: URL? { Common.folder?.appending(path: "tiles.json") }
    private static var taps: URL? { Common.folder?.appending(path: "taps", directoryHint: .isDirectory) }

    static func all() -> [Tile] {
        guard let file, let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode([Tile].self, from: data)) ?? []
    }

    static func save(_ tiles: [Tile]) {
        guard let file, let data = try? JSONEncoder().encode(tiles) else { return }
        try? data.write(to: file, options: .atomic)
    }

    static func press(_ pressed: Pressed) throws {
        guard let taps else { throw CocoaError(.fileNoSuchFile) }
        var tiles = all()
        guard let index = tiles.firstIndex(where: { $0.id == pressed.tile }), tiles[index].planks.indices.contains(pressed.at),
              tiles[index].planks[pressed.at].name == pressed.name else { return }
        try FileManager.default.createDirectory(at: taps, withIntermediateDirectories: true)
        try JSONEncoder().encode(pressed).write(to: taps.appending(path: "\(Date.now.timeIntervalSince1970)-\(pressed.id)"), options: .atomic)
        tiles[index].planks[pressed.at] = tiles[index].planks[pressed.at].tapped(pressed.tap)
        save(tiles)
    }

    static func waiting() -> [(file: URL, pressed: Pressed)] {
        guard let taps else { return [] }
        let files = (try? FileManager.default.contentsOfDirectory(at: taps, includingPropertiesForKeys: nil)) ?? []
        return files.sorted { $0.lastPathComponent < $1.lastPathComponent }.compactMap { file in
            guard let data = try? Data(contentsOf: file) else { return nil }
            return (try? JSONDecoder().decode(Pressed.self, from: data)).map { (file, $0) }
        }
    }

    static func forgetAll() {
        for place in [file, taps].compactMap(\.self) { try? FileManager.default.removeItem(at: place) }
    }
}

struct TileFace<Control: View>: View {
    let tile: Tile
    var room = Int.max
    @ViewBuilder let control: (Int, String, Tap, AnyView) -> Control

    var body: some View {
        let shown = Array(tile.planks.prefix(room).enumerated())
        VStack(alignment: .leading, spacing: 7) {
            ForEach(shown, id: \.offset) { at, plank in row(at, plank) }
            if tile.planks.count > shown.count {
                Text("\(tile.planks.count - shown.count) more").font(.caption2).foregroundStyle(.secondary)
            }
        }
        .font(.footnote)
        .privacySensitive()
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func row(_ at: Int, _ plank: Tile.Plank) -> some View {
        switch plank {
        case let .text(text, big, mood):
            Text(text).font(big ? .title3.weight(.semibold) : .footnote).foregroundStyle(mood.color).lineLimit(big ? 2 : 3)
        case let .fact(name, value, mood): sides(name, value, mood.color)
        case let .gauge(name, percent, about, mood):
            VStack(spacing: 3) {
                sides(name, about.isEmpty ? "\(percent)%" : about, Tone.fg)
                ProgressView(value: Double(percent), total: 100).tint(mood == .plain ? Tone.primary : mood.color)
            }
        case let .check(name, on):
            control(at, on ? "Untick \(name)" : "Tick \(name)", .tick(!on), AnyView(HStack(spacing: 7) {
                Image(systemName: on ? "checkmark.square.fill" : "square").foregroundStyle(on ? Tone.primary : Tone.faint)
                Text(name).strikethrough(on).foregroundStyle(on ? Tone.faint : Tone.fg).lineLimit(1)
            }))
        case let .count(name, count):
            HStack(spacing: 8) {
                Text(name).lineLimit(1)
                Spacer(minLength: 2)
                control(at, "Fewer \(name)", .add(-1), AnyView(Image(systemName: "minus.circle")))
                Text("\(count)").monospacedDigit().fontWeight(.medium)
                control(at, "More \(name)", .add(1), AnyView(Image(systemName: "plus.circle")))
            }
        case let .button(name, _):
            control(at, name, .push, AnyView(
                Text(name).fontWeight(.medium).lineLimit(1).padding(.vertical, 5).frame(maxWidth: .infinity)
                    .background(Tone.primary.opacity(0.14), in: .rect(cornerRadius: 8)).foregroundStyle(Tone.primary)
            ))
        }
    }

    private func sides(_ name: String, _ value: String, _ color: Color) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).foregroundStyle(.secondary).lineLimit(1)
            Spacer(minLength: 4)
            Text(value).fontWeight(.medium).foregroundStyle(color).lineLimit(1)
        }
    }
}

private extension Tile.Mood {
    var color: Color {
        switch self {
        case .plain: Tone.fg
        case .good: Tone.ok
        case .warn: Tone.warn
        case .bad: Tone.bad
        case .info: Tone.info
        }
    }
}
