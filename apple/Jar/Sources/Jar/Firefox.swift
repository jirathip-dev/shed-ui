import Foundation

enum Firefox {
    static func cookies(in file: URL) throws -> Taken {
        let asked = "SELECT * FROM moz_cookies"
        let answers = try rows(of: file, ["PRAGMA user_version", asked])
        let version = answers[0].first?["user_version"] as? Int64 ?? 0
        let usual = answers[1].filter { ($0["originAttributes"] as? String ?? "").isEmpty }
        let cookies = usual.compactMap { cookie($0, version: version) }
        return Taken(cookies: cookies, skipped: answers[1].count - cookies.count)
    }

    private static func cookie(_ line: Line, version: Int64) -> Cookie? {
        guard let host = line["host"] as? String, let name = line["name"] as? String, !host.isEmpty else { return nil }
        let ends = Double(line["expiry"] as? Int64 ?? 0) / (version >= 16 ? 1_000 : 1)
        var site = line["sameSite"] as? Int64
        if (10...14).contains(version), site == 1, line["rawSameSite"] as? Int64 == 0 { site = nil }
        return Cookie(
            name: name, value: line["value"] as? String ?? "", host: host, path: line["path"] as? String ?? "/",
            secure: line["isSecure"] as? Int64 == 1, hidden: line["isHttpOnly"] as? Int64 == 1,
            ends: ends > 0 ? ends : nil, site: policy(site))
    }

    static func profiles(_ text: String) -> [Profile] {
        var all: [[String: String]] = []
        var inside = false
        for line in text.split(whereSeparator: \.isNewline).map({ $0.trimmingCharacters(in: .whitespaces) }) {
            if line.hasPrefix("[") {
                inside = line.lowercased().wholeMatch(of: /\[profile\d+\]/) != nil
                if inside { all.append([:]) }
            } else if inside, let cut = line.firstIndex(of: "=") {
                all[all.count - 1][line[..<cut].lowercased()] = String(line[line.index(after: cut)...])
            }
        }
        return all.compactMap { one in
            guard let folder = one["path"], !folder.split(separator: "/").contains("..") else { return nil }
            guard folder.hasPrefix("/") == (one["isrelative"] == "0") else { return nil }
            return Profile(folder: folder, name: one["name"] ?? folder)
        }
    }
}
