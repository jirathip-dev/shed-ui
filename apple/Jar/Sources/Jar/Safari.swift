import Foundation

enum Safari {
    static func cookies(in file: URL) throws -> Taken {
        do {
            return Taken(cookies: try read(Data(contentsOf: file)), skipped: 0)
        } catch let error as CocoaError where error.code == .fileReadNoPermission {
            throw Trouble("macOS keeps Safari's cookies closed. Give this app Full Disk Access first", access: true)
        }
    }

    static func read(_ data: Data) throws -> [Cookie] {
        let all = Bytes(data)
        guard data.prefix(4) == Data("cook".utf8) else { throw Bytes.broken }
        let count = try all.number(4, big: true)
        var start = 8 + count * 4
        var cookies: [Cookie] = []
        for page in 0..<count {
            let size = try all.number(8 + page * 4, big: true)
            let bytes = try all.part(start, size)
            start += size
            for one in 0..<(try bytes.number(4)) {
                let place = try bytes.number(8 + one * 4)
                let record = try bytes.part(place, bytes.number(place))
                if let cookie = try cookie(record) { cookies.append(cookie) }
            }
        }
        return cookies
    }

    private static func cookie(_ record: Bytes) throws -> Cookie? {
        let flags = try record.number(8)
        let words = try [16, 20, 24, 28].map { try record.text(record.number($0)) }
        guard !words[0].isEmpty, !words[1].isEmpty else { return nil }
        let ends = try record.date(40)
        return Cookie(
            name: words[1], value: words[3], host: words[0], path: words[2].isEmpty ? "/" : words[2],
            secure: flags & 1 != 0, hidden: flags & 4 != 0,
            ends: ends > 0 ? ends + Date.timeIntervalBetween1970AndReferenceDate : nil, site: "lax")
    }
}

struct Bytes {
    static let broken = Trouble("Safari's cookies are kept in a form this app does not know")
    private let all: [UInt8]

    init(_ data: some Sequence<UInt8>) { all = Array(data) }

    func part(_ start: Int, _ count: Int) throws -> Bytes {
        guard start >= 0, count >= 0, start <= all.count, count <= all.count - start else { throw Self.broken }
        return Bytes(all[start..<start + count])
    }

    func number(_ start: Int, big: Bool = false) throws -> Int {
        let four = try part(start, 4).all
        return (big ? four : four.reversed()).reduce(0) { $0 << 8 | Int($1) }
    }

    func date(_ start: Int) throws -> Double {
        let bits = try part(start, 8).all.reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
        return Double(bitPattern: bits)
    }

    func text(_ start: Int) throws -> String {
        guard start < all.count else { throw Self.broken }
        return String(decoding: all[start...].prefix { $0 != 0 }, as: UTF8.self)
    }
}
