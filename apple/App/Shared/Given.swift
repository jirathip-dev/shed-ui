import Foundation

nonisolated struct Given: Identifiable {
    struct Note: Codable {
        var text: String
        var thread: String?
        var files: [String]
        var at = Date.now
    }

    let folder: URL
    let note: Note

    var id: String { folder.lastPathComponent }

    var files: [(name: String, bytes: Data)] {
        note.files.enumerated().compactMap { index, name in
            (try? Data(contentsOf: folder.appending(path: "\(index)"))).map { (name, $0) }
        }
    }

    private static var inbox: URL? { Common.folder?.appending(path: "inbox") }

    static func all() -> [Given] {
        guard let inbox else { return [] }
        let folders = try? FileManager.default.contentsOfDirectory(at: inbox, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)
        return (folders ?? []).compactMap { folder in
            guard let data = try? Data(contentsOf: folder.appending(path: "note.json")) else { return nil }
            return (try? JSONDecoder().decode(Note.self, from: data)).map { Given(folder: folder, note: $0) }
        }
        .sorted { $0.note.at < $1.note.at }
    }

    static func leave(_ text: String, for thread: String?, files: [(name: String, place: URL)]) throws {
        guard let inbox else { throw CocoaError(.fileNoSuchFile) }
        let id = UUID().uuidString
        let draft = inbox.appending(path: ".\(id)")
        try FileManager.default.createDirectory(at: draft, withIntermediateDirectories: true)
        for (index, file) in files.enumerated() {
            try FileManager.default.copyItem(at: file.place, to: draft.appending(path: "\(index)"))
        }
        let note = Note(text: text, thread: thread, files: files.map(\.name))
        try JSONEncoder().encode(note).write(to: draft.appending(path: "note.json"))
        try FileManager.default.moveItem(at: draft, to: inbox.appending(path: id))
    }

    func renew() { try? FileManager.default.moveItem(at: folder, to: folder.deletingLastPathComponent().appending(path: UUID().uuidString)) }

    func forget() { try? FileManager.default.removeItem(at: folder) }

    static func forgetAll() {
        if let inbox { try? FileManager.default.removeItem(at: inbox) }
    }
}
