import CommonCrypto
import CryptoKit
import Foundation
import SQLite3
import Testing

@testable import Jar

private final class Place {
    let url = FileManager.default.temporaryDirectory.appending(path: "jar-test-\(UUID().uuidString)", directoryHint: .isDirectory)
    var home: Home { Home(url) }

    func folder(_ path: String) throws -> URL {
        let at = url.appending(path: "Library/Application Support/\(path)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: at, withIntermediateDirectories: true)
        return at
    }

    func database(_ path: String, _ name: String, _ script: String) throws -> URL {
        let file = try folder(path).appending(path: name)
        var made: OpaquePointer?
        #expect(sqlite3_open(file.path(percentEncoded: false), &made) == SQLITE_OK)
        #expect(sqlite3_exec(made, script, nil, nil, nil) == SQLITE_OK)
        sqlite3_close(made)
        return file
    }

    deinit { try? FileManager.default.removeItem(at: url) }
}

private let firefox = """
    PRAGMA user_version = 16;
    CREATE TABLE moz_cookies (name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, isSecure INTEGER,
        isHttpOnly INTEGER, sameSite INTEGER, originAttributes TEXT);
    INSERT INTO moz_cookies VALUES ('sid', 'one', '.example.com', '/', 4000000000000, 1, 1, 2, ''),
        ('old', 'x', 'example.com', '/', 1000, 0, 0, 0, ''), ('box', 'y', 'example.com', '/', 0, 0, 0, 0, '^userContextId=1');
    """

@Test func firefoxGivesItsUsualCookiesThatStillCount() throws {
    let place = Place()
    let ini = "[Install1]\nDefault=a\n[Profile0]\nName=Work\nIsRelative=1\nPath=Profiles/a\n[Profile1]\nName=Out\nIsRelative=1\nPath=../b\n"
    try Data(ini.utf8).write(to: place.folder("Firefox").appending(path: "profiles.ini"))
    #expect(place.home.browsers().isEmpty)
    _ = try place.database("Firefox/Profiles/a", "cookies.sqlite", firefox)
    let work = Profile(folder: "Profiles/a", name: "Work")
    #expect(place.home.browsers() == [Found(id: "firefox", name: "Firefox", open: false, profiles: [work])])
    let taken = try place.home.cookies(of: "firefox", "Profiles/a")
    let kept = Cookie(
        name: "sid", value: "one", host: ".example.com", path: "/", secure: true, hidden: true, ends: 4_000_000_000, site: "strict")
    #expect(taken == Taken(cookies: [kept], skipped: 1))
    #expect(throws: Trouble("Firefox has no such profile")) { try place.home.cookies(of: "firefox", "../b") }
}

@Test func chromiumOpensWhatItsKeyFits() throws {
    let key = try Chromium.key(from: "peanuts")
    let bound = Data(SHA256.hash(data: Data(".example.com".utf8))) + Data("secret".utf8)
    let sealed = try #require(Chromium.crypted(bound, key: key, way: CCOperation(kCCEncrypt)))
    let hex = (Data("v10".utf8) + sealed).map { String(format: "%02x", $0) }.joined()
    let script = """
        CREATE TABLE meta (key TEXT, value TEXT); INSERT INTO meta VALUES ('version', '24');
        CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT, expires_utc INTEGER,
            is_secure INTEGER, is_httponly INTEGER, samesite INTEGER, top_frame_site_key TEXT);
        INSERT INTO cookies VALUES ('.example.com', 'sid', '', x'\(hex)', '/', 15644473600000000, 1, 1, 1, ''),
            ('other.com', 'moved', '', x'\(hex)', '/', 0, 1, 1, -1, ''), ('a.com', 'part', 'v', x'', '/', 0, 1, 1, 0, 'https://b.com'),
            ('a.com', 'plain', 'v', x'', '/', 0, 0, 0, 0, '');
        """
    let place = Place()
    let file = try place.database("Google/Chrome/Default/Network", "Cookies", script)
    let taken = try Chromium.cookies(in: file) { "peanuts" }
    #expect(taken.cookies.map(\.name) == ["sid", "plain"])
    #expect(taken.cookies[0].value == "secret" && taken.cookies[0].ends == 4_000_000_000 && taken.cookies[0].site == "lax")
    #expect(taken.cookies[1].ends == nil && taken.skipped == 2)
    #expect(try Chromium.cookies(in: file) { "walnuts" }.cookies.map(\.name) == ["plain"])
}

@Test func theKeyIsTheOneChromiumMakes() throws {
    let key = try Chromium.key(from: "peanuts").map { String(format: "%02x", $0) }.joined()
    #expect(key == "d9a09d499b4e1b7461f28e67972c6dbd")
}

@Test func anOpenChromeIsLeftAlone() throws {
    let place = Place()
    _ = try place.database("Google/Chrome/Profile 2", "Cookies", "CREATE TABLE cookies (a)")
    let root = try place.folder("Google/Chrome")
    try Data(#"{"profile":{"info_cache":{"Profile 2":{"name":"Home"},"../x":{"name":"Bad"}}}}"#.utf8)
        .write(to: root.appending(path: "Local State"))
    let lock = root.appending(path: "SingletonLock").path(percentEncoded: false)
    try FileManager.default.createSymbolicLink(atPath: lock, withDestinationPath: "some-mac-\(getpid())")
    let found = try #require(place.home.browsers().first)
    #expect(found.open && found.profiles == [Profile(folder: "Profile 2", name: "Home")])
    #expect(throws: Trouble("Close Chrome first")) { try place.home.cookies(of: "chrome", "Profile 2") }
}

private func little(_ number: Int) -> Data { withUnsafeBytes(of: UInt32(number).littleEndian) { Data($0) } }
private func big(_ number: Int) -> Data { withUnsafeBytes(of: UInt32(number).bigEndian) { Data($0) } }

@Test func safariKeepsItsOwnForm() throws {
    let words = [".example.com", "sid", "/", "value"].map { Data($0.utf8) + [0] }
    var starts = [56]
    for word in words { starts.append(starts[starts.count - 1] + word.count) }
    var record = little(starts[4]) + little(0) + little(5) + little(0)
    for start in starts.prefix(4) { record += little(start) }
    record += Data(count: 8) + withUnsafeBytes(of: 3_000_000_000.0.bitPattern.littleEndian) { Data($0) } + Data(count: 8)
    record += words.reduce(Data(), +)
    let page = big(256) + little(1) + little(16) + little(0) + record
    let file = Data("cook".utf8) + big(1) + big(page.count) + page
    let cookie = try #require(Safari.read(file).first)
    #expect(cookie.host == ".example.com" && cookie.name == "sid" && cookie.value == "value")
    #expect(cookie.secure && cookie.hidden && cookie.ends == 3_978_307_200)
    for cut in [3, 9, 20, 40, file.count - 1] {
        #expect(throws: (any Error).self) { try Safari.read(file.prefix(cut)) }
    }
}
