import Foundation

public struct Cookie: Codable, Equatable, Sendable {
    public var name: String
    public var value: String
    public var host: String
    public var path: String
    public var secure: Bool
    public var hidden: Bool
    public var ends: Double?
    public var site: String?
}

public struct Taken: Equatable, Sendable {
    public var cookies: [Cookie]
    public var skipped: Int
}

public struct Trouble: LocalizedError, Equatable {
    public var errorDescription: String?
    public var access = false

    init(_ text: String, access: Bool = false) {
        (errorDescription, self.access) = (text, access)
    }
}

func policy(_ column: Int64?) -> String? {
    switch column {
    case 1: "lax"
    case 2: "strict"
    default: nil
    }
}
