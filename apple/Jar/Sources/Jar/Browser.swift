import Foundation

public struct Profile: Codable, Equatable, Sendable {
    public var folder: String
    public var name: String
}

public struct Found: Codable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var open: Bool
    public var profiles: [Profile]
}

struct Browser {
    enum Engine: Equatable {
        case chromium(service: String, account: String)
        case firefox
        case safari
    }

    let id: String
    let name: String
    let folder: String
    let engine: Engine

    private static func chromium(_ name: String, _ folder: String, service: String? = nil, as shown: String? = nil) -> Browser {
        Browser(
            id: name.lowercased().replacing(" ", with: "-"), name: shown ?? name,
            folder: "Library/Application Support/\(folder)",
            engine: .chromium(service: service ?? "\(name) Safe Storage", account: name))
    }

    static let all = [
        chromium("Arc", "Arc/User Data"),
        chromium("Brave", "BraveSoftware/Brave-Browser"),
        chromium("Chrome", "Google/Chrome"),
        chromium("Chromium", "Chromium"),
        Browser(id: "firefox", name: "Firefox", folder: "Library/Application Support/Firefox", engine: .firefox),
        chromium("Helium", "net.imput.helium", service: "Helium Storage Key"),
        chromium("Microsoft Edge", "Microsoft Edge"),
        chromium("Opera", "com.operasoftware.Opera"),
        Browser(id: "safari", name: "Safari", folder: "Library/Containers/com.apple.Safari/Data/Library/Cookies", engine: .safari),
        chromium("Vivaldi", "Vivaldi"),
        Browser(id: "zen", name: "Zen", folder: "Library/Application Support/zen", engine: .firefox),
    ]
}

public struct Home {
    let place: URL

    public init(_ place: URL) { self.place = place }

    private func root(_ browser: Browser) -> URL { place.appending(path: browser.folder, directoryHint: .isDirectory) }

    private func file(_ browser: Browser, _ folder: String) -> URL? {
        let at = folder.hasPrefix("/") ? URL(filePath: folder) : root(browser).appending(path: folder)
        let names =
            switch browser.engine {
            case .chromium: ["Network/Cookies", "Cookies"]
            case .firefox: ["cookies.sqlite"]
            case .safari: ["Cookies.binarycookies"]
            }
        return names.map { at.appending(path: $0) }.first { isFile($0) }
    }

    private func isFile(_ url: URL) -> Bool {
        var folder: ObjCBool = false
        return FileManager.default.fileExists(atPath: url.path(percentEncoded: false), isDirectory: &folder) && !folder.boolValue
    }

    private func profiles(_ browser: Browser) -> [Profile] {
        let root = root(browser)
        let all =
            switch browser.engine {
            case .chromium: Chromium.profiles(try? Data(contentsOf: root.appending(path: "Local State")))
            case .firefox: Firefox.profiles((try? String(contentsOf: root.appending(path: "profiles.ini"), encoding: .utf8)) ?? "")
            case .safari: [Profile(folder: ".", name: "Safari")] + safariProfiles(root)
            }
        return all.filter { file(browser, $0.folder) != nil }
    }

    private func safariProfiles(_ root: URL) -> [Profile] {
        let library = root.deletingLastPathComponent()
        let ask = "SELECT title, external_uuid FROM bookmarks WHERE parent = 0 AND type = 1 AND subtype = 2 AND deleted = 0"
        let named = (try? rows(of: library.appending(path: "Safari/SafariTabs.db"), [ask]).first) ?? []
        return named.compactMap { line in
            guard let id = (line["external_uuid"] as? String).flatMap(UUID.init(uuidString:))?.uuidString else { return nil }
            let folder = library.appending(path: "WebKit/WebsiteDataStore/\(id.lowercased())/Cookies")
            return Profile(folder: folder.path(percentEncoded: false), name: line["title"] as? String ?? id)
        }
    }

    private func isOpen(_ browser: Browser, _ profiles: [Profile]) -> Bool {
        let root = root(browser)
        switch browser.engine {
        case .chromium:
            let lock = root.appending(path: "SingletonLock").path(percentEncoded: false)
            guard let owner = try? FileManager.default.destinationOfSymbolicLink(atPath: lock) else { return false }
            guard let id = owner.split(separator: "-").last.flatMap({ pid_t($0) }), id > 0 else { return true }
            return kill(id, 0) == 0 || errno != ESRCH
        case .firefox:
            return profiles.contains { profile in
                let at = profile.folder.hasPrefix("/") ? URL(filePath: profile.folder) : root.appending(path: profile.folder)
                return isHeld(at.appending(path: ".parentlock"))
            }
        case .safari: return false
        }
    }

    private func isHeld(_ lock: URL) -> Bool {
        let file = open(lock.path(percentEncoded: false), O_RDWR)
        guard file >= 0 else { return false }
        defer { close(file) }
        var asked = flock(l_start: 0, l_len: 0, l_pid: 0, l_type: Int16(F_WRLCK), l_whence: Int16(SEEK_SET))
        return fcntl(file, F_GETLK, &asked) == 0 && asked.l_type != Int16(F_UNLCK)
    }

    public func browsers() -> [Found] {
        Browser.all.compactMap { browser in
            let profiles = profiles(browser)
            guard !profiles.isEmpty else { return nil }
            return Found(id: browser.id, name: browser.name, open: isOpen(browser, profiles), profiles: profiles)
        }
    }

    public func cookies(of id: String, _ folder: String, now: Date = .now) throws -> Taken {
        guard let browser = Browser.all.first(where: { $0.id == id }) else { throw Trouble("There is no browser \(id)") }
        let profiles = profiles(browser)
        guard profiles.contains(where: { $0.folder == folder }), let file = file(browser, folder) else {
            throw Trouble("\(browser.name) has no such profile")
        }
        guard !isOpen(browser, profiles) else { throw Trouble("Close \(browser.name) first") }
        var taken =
            switch browser.engine {
            case .chromium(let service, let account):
                try Chromium.cookies(in: file) { try Chromium.secret(service, account) }
            case .firefox: try Firefox.cookies(in: file)
            case .safari: try Safari.cookies(in: file)
            }
        taken.cookies.removeAll { $0.ends.map { $0 <= now.timeIntervalSince1970 } ?? false }
        return taken
    }
}
