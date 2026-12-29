import Foundation

nonisolated enum Common {
    static let group = "group.com.jirathip.shedui"
    static var folder: URL? { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) }

    static func tidy() {
        for old in ["tiles.json", "taps"] {
            if let old = folder?.appending(path: old) { try? FileManager.default.removeItem(at: old) }
        }
    }
}

nonisolated struct Glance: Codable, Equatable {
    enum State: String, Codable {
        case working, asking, failed, done, quiet

        var busy: Bool { self == .working || self == .asking }
    }

    enum Deed: String, Codable {
        case working, reading, writing, testing, reviewing
    }

    struct Doing: Codable, Hashable {
        let deed: Deed
        let since: Date
    }

    struct Line: Codable, Hashable, Identifiable {
        let id: String
        let title: String
        let project: String
        let state: State
        let since: Date
        var doing: Doing?

        var steady: Line {
            var line = self
            line.doing = nil
            return line
        }

        var link: URL { URL(string: "shed-ui://thread")!.appending(path: id) }
    }

    struct Meter: Codable, Hashable {
        let name: String
        let about: String
        let percent: Int
    }

    static let fresh: TimeInterval = 10 * 60
    static let start = URL(string: "shed-ui://new")

    var read = Date.now
    var lines: [Line] = []
    var meters: [Meter] = []

    var news: [Line] {
        let order: [State] = [.asking, .working, .failed, .done]
        return order.flatMap { state in lines.filter { $0.state == state } }
    }

    private static var file: URL? { Common.folder?.appending(path: "glance.json") }

    static func load() -> Glance? {
        guard let file, let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(Glance.self, from: data)
    }

    func save() {
        guard let file = Self.file, let data = try? JSONEncoder().encode(self) else { return }
        try? data.write(to: file, options: .atomic)
    }

    static func forget() {
        if let file { try? FileManager.default.removeItem(at: file) }
    }
}
