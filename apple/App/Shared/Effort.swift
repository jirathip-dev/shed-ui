import ActivityKit
import Foundation

nonisolated struct Effort: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        let lines: [Glance.Line]
        let more: Int
    }
}
