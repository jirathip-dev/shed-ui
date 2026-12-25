import CommonCrypto
import CryptoKit
import Foundation
import Security

enum Chromium {
    static let epoch = 11_644_473_600.0

    static func cookies(in file: URL, secret: () throws -> String) throws -> Taken {
        let asked = "SELECT * FROM cookies"
        let answers = try rows(of: file, ["SELECT value FROM meta WHERE key = 'version'", asked])
        let stored = answers[0].first?["value"]
        let version = stored as? Int64 ?? (stored as? String).flatMap(Int64.init) ?? 0
        let usual = answers[1].filter { ($0["top_frame_site_key"] as? String ?? "").isEmpty }
        let locked = usual.contains { ($0["encrypted_value"] as? Data)?.isEmpty == false }
        let key = locked ? try key(from: secret()) : Data()
        let cookies = usual.compactMap { cookie($0, key: key, version: version) }
        return Taken(cookies: cookies, skipped: answers[1].count - cookies.count)
    }

    private static func cookie(_ line: Line, key: Data, version: Int64) -> Cookie? {
        guard let host = line["host_key"] as? String, let name = line["name"] as? String, !host.isEmpty else { return nil }
        let hidden = line["encrypted_value"] as? Data ?? Data()
        let plain = hidden.isEmpty ? line["value"] as? String : open(hidden, key: key, host: host, version: version)
        guard let value = plain else { return nil }
        let ends = Double(line["expires_utc"] as? Int64 ?? 0) / 1_000_000
        return Cookie(
            name: name, value: value, host: host, path: line["path"] as? String ?? "/",
            secure: line["is_secure"] as? Int64 == 1, hidden: line["is_httponly"] as? Int64 == 1,
            ends: ends > 0 ? ends - epoch : nil, site: policy(line["samesite"] as? Int64))
    }

    static func open(_ hidden: Data, key: Data, host: String, version: Int64) -> String? {
        let sealed = hidden.prefix(3) == Data("v10".utf8)
        guard var plain = sealed ? decrypted(Data(hidden.dropFirst(3)), key: key) : hidden else { return nil }
        if version >= 24 {
            guard plain.prefix(32) == Data(SHA256.hash(data: Data(host.utf8))) else { return nil }
            plain = Data(plain.dropFirst(32))
        }
        return String(data: plain, encoding: .utf8)
    }

    static func key(from secret: String) throws -> Data {
        let salt = Array("saltysalt".utf8)
        var key = [UInt8](repeating: 0, count: kCCKeySizeAES128)
        let done = CCKeyDerivationPBKDF(
            CCPBKDFAlgorithm(kCCPBKDF2), secret, secret.utf8.count, salt, salt.count,
            CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA1), 1_003, &key, key.count)
        guard done == kCCSuccess else { throw Trouble("Its key cannot be used") }
        return Data(key)
    }

    private static func decrypted(_ data: Data, key: Data) -> Data? {
        crypted(data, key: key, way: CCOperation(kCCDecrypt))
    }

    static func crypted(_ data: Data, key: Data, way: CCOperation) -> Data? {
        let start = [UInt8](repeating: 0x20, count: kCCBlockSizeAES128)
        var out = [UInt8](repeating: 0, count: data.count + kCCBlockSizeAES128)
        var count = 0
        let done = CCCrypt(
            way, CCAlgorithm(kCCAlgorithmAES), CCOptions(kCCOptionPKCS7Padding), Array(key), key.count, start,
            Array(data), data.count, &out, out.count, &count)
        return done == kCCSuccess ? Data(out.prefix(count)) : nil
    }

    static func secret(_ service: String, _ account: String) throws -> String {
        let ask: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: account, kSecReturnData: true,
        ]
        var found: CFTypeRef?
        switch SecItemCopyMatching(ask as CFDictionary, &found) {
        case errSecSuccess:
            guard let data = found as? Data, let secret = String(data: data, encoding: .utf8) else {
                throw Trouble("Its key in the keychain cannot be used")
            }
            return secret
        case errSecItemNotFound: throw Trouble("Its key is not in your keychain")
        default: throw Trouble("The keychain did not give out its key. Try again and choose Allow")
        }
    }

    static func profiles(_ state: Data?) -> [Profile] {
        struct State: Decodable {
            struct One: Decodable { var name: String? }
            struct All: Decodable { var info_cache: [String: One]? }
            var profile: All?
        }
        let state = state.flatMap { try? JSONDecoder().decode(State.self, from: $0) }
        let all = state?.profile?.info_cache ?? ["Default": .init(name: nil)]
        let safe = all.filter { !$0.key.contains("/") && !["", ".", ".."].contains($0.key) }
        return safe.sorted { $0.key.localizedStandardCompare($1.key) == .orderedAscending }
            .map { Profile(folder: $0.key, name: $0.value.name ?? $0.key) }
    }
}
