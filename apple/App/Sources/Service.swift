import Foundation
import Security

struct Service: Codable, Equatable {
    let url: String
    let token: String
    let host: String

    private static let query: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "com.jirathip.shedui",
        kSecAttrAccount: "service",
    ]

    static func load() -> Service? {
        var found: CFTypeRef?
        let ask = query.merging([kSecReturnData: true]) { $1 }
        guard SecItemCopyMatching(ask as CFDictionary, &found) == errSecSuccess, let data = found as? Data else {
            return nil
        }
        return try? JSONDecoder().decode(Service.self, from: data)
    }

    func save() throws {
        Self.forget()
        let add = try Self.query.merging([
            kSecValueData: JSONEncoder().encode(self),
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 }
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(status))
        }
    }

    static func forget() {
        SecItemDelete(query as CFDictionary)
    }
}
