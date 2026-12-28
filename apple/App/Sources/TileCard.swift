import ShedFFI
import SwiftUI
import WidgetKit

extension Tile {
    init(_ board: Board) {
        self.init(id: board.id, title: board.title, thread: board.thread, planks: board.parts.map(Plank.init))
    }
}

extension Tile.Mood {
    init(_ tone: ShedFFI.Tone) {
        self = switch tone {
        case .plain: .plain
        case .good: .good
        case .warn: .warn
        case .bad: .bad
        case .info: .info
        }
    }
}

extension Tile.Plank {
    init(_ slab: Slab) {
        self = switch slab {
        case let .text(text, big, tone): .text(text, big: big, mood: .init(tone))
        case let .fact(name, value, tone): .fact(name, value: value, mood: .init(tone))
        case let .gauge(name, percent, about, tone): .gauge(name, percent: Int(percent), about: about, mood: .init(tone))
        case let .check(name, on): .check(name, on: on)
        case let .count(name, count): .count(name, count: count)
        case let .button(name, .open(url)): .button(name, open: url)
        case let .button(name, _): .button(name, open: nil)
        }
    }
}

extension Tile.Pressed {
    var command: Command {
        let place = UInt32(clamping: at)
        return switch tap {
        case let .tick(on): .board(.poke(board: tile, at: place, name: name, poke: .tick(on)))
        case let .add(by): .board(.poke(board: tile, at: place, name: name, poke: .add(by)))
        case .push: .board(.push(board: tile, at: place, name: name))
        }
    }
}

extension Model {
    func tile() async { await alone(tileOnce) }

    private func tileOnce() async {
        for (file, pressed) in Tile.waiting() {
            do {
                _ = try await post(pressed.command, once: pressed.id.uuidString)
            } catch Trouble.Refused(let message) {
                notice = message
            } catch {
                notice = message(error)
                continue
            }
            try? FileManager.default.removeItem(at: file)
        }
        guard link == .online, waiting.isEmpty, case let .boards(boards)? = try? await attempt(.board(.list)) else { return }
        let tiles = boards.map(Tile.init)
        guard Tile.waiting().isEmpty, tiles != Tile.all() else { return }
        Tile.save(tiles)
        WidgetCenter.shared.reloadTimelines(ofKind: "tile")
    }

    func push(_ tile: Tile, _ at: Int) {
        guard tile.planks.indices.contains(at), case let .button(name, open) = tile.planks[at] else { return }
        if let open, let url = URL(string: open) {
            UIApplication.shared.open(url)
        } else {
            Task { if await ask(Tile.Pressed(tile: tile.id, at: at, name: name, tap: .push).command) != nil { notice = "Sent" } }
        }
    }

    func push(from url: URL) {
        let parts = url.pathComponents.dropFirst()
        guard parts.count >= 3, let id = parts.first, let at = parts.dropFirst().first.flatMap({ Int($0) }),
              let tile = Tile.all().first(where: { $0.id == id }), tile.link(at) == url
        else { return notice = "The agent changed that widget" }
        push(tile, at)
    }
}

struct TileCard: View {
    let board: Board
    var about = ""
    @Environment(Model.self) private var model
    @State private var telling = false

    var body: some View {
        let tile = Tile(board)
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(tile.title).font(.subheadline.weight(.medium))
                Spacer(minLength: 0)
                if !about.isEmpty { Text(about).font(.caption).foregroundStyle(Tone.muted).lineLimit(1) }
            }
            TileFace(tile: tile) { at, name, tap, label in
                Button {
                    if tap == .push { model.push(tile, at) } else {
                        model.later(Tile.Pressed(tile: tile.id, at: at, name: tile.planks[at].name, tap: tap).command)
                    }
                } label: { label }
                    .buttonStyle(.plain).accessibilityLabel(name)
            }
            Button("Add to Home Screen", systemImage: "plus.app") { telling = true }.font(.footnote)
        }
        .padding(14)
        .modifier(Raised())
        .task(id: board) { await model.tile() }
        .alert("Add “\(board.title)”", isPresented: $telling) {
            Button("OK") {}
        } message: {
            Text("1. Touch and hold an empty place on your Home Screen, then tap Edit and Add Widget.\n"
                + "2. Search for shed-ui and add “Made by an agent”.\n"
                + "3. Touch and hold it, tap Edit Widget and choose “\(board.title)”.")
        }
    }
}
