import Foundation
import SQLite3

typealias Line = [String: Any]

/// Rows of a database that another app owns. It reads a copy, so that the original is never written to.
func rows(of file: URL, _ asks: [String]) throws -> [[Line]] {
    let files = FileManager.default
    let place = files.temporaryDirectory.appending(path: "shed-ui-jar-\(UUID().uuidString)", directoryHint: .isDirectory)
    try files.createDirectory(at: place, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    defer { try? files.removeItem(at: place) }
    let copy = place.appending(path: "copy")
    try files.copyItem(at: file, to: copy)
    let journal = URL(filePath: file.path(percentEncoded: false) + "-wal")
    if files.fileExists(atPath: journal.path(percentEncoded: false)) {
        try files.copyItem(at: journal, to: place.appending(path: "copy-wal"))
    }
    var opened: OpaquePointer?
    defer { sqlite3_close(opened) }
    guard sqlite3_open_v2(copy.path(percentEncoded: false), &opened, SQLITE_OPEN_READWRITE, nil) == SQLITE_OK else {
        throw Trouble("Its cookies cannot be read")
    }
    return try asks.map { try answer(opened, $0) }
}

private func answer(_ database: OpaquePointer?, _ ask: String) throws -> [Line] {
    var statement: OpaquePointer?
    defer { sqlite3_finalize(statement) }
    guard sqlite3_prepare_v2(database, ask, -1, &statement, nil) == SQLITE_OK else {
        throw Trouble("Its cookies are kept in a form this app does not know")
    }
    var all: [Line] = []
    while true {
        switch sqlite3_step(statement) {
        case SQLITE_ROW: all.append(line(statement))
        case SQLITE_DONE: return all
        default: throw Trouble("Its cookies cannot be read to the end")
        }
    }
}

private func line(_ statement: OpaquePointer?) -> Line {
    var line: Line = [:]
    for column in 0..<sqlite3_column_count(statement) {
        guard let name = sqlite3_column_name(statement, column).map({ String(cString: $0) }) else { continue }
        let count = Int(sqlite3_column_bytes(statement, column))
        switch sqlite3_column_type(statement, column) {
        case SQLITE_INTEGER: line[name] = sqlite3_column_int64(statement, column)
        case SQLITE_FLOAT: line[name] = sqlite3_column_double(statement, column)
        case SQLITE_TEXT: line[name] = sqlite3_column_text(statement, column).map { String(cString: $0) }
        case SQLITE_BLOB: line[name] = sqlite3_column_blob(statement, column).map { Data(bytes: $0, count: count) }
        default: break
        }
    }
    return line
}
