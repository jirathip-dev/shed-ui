import Foundation
import Observation

/// Changes to a file, which outlive the view they were typed in until they are saved.
@Observable
final class Edit {
    private(set) var was: String
    var mine: String
    private(set) var theirs: String?
    private(set) var saving = false
    private var unsure = false

    init(_ text: String) { (was, mine) = (text, text) }

    var saved: Bool { mine == was && !unsure && theirs == nil }

    /// Save until the service has the newest text. What is typed meanwhile goes with the next round.
    func save(with send: (_ was: String, _ text: String) async throws -> Outcome) async throws {
        guard !saving else { return }
        saving = true
        defer { saving = false }
        while !saved, theirs == nil {
            let text = mine
            unsure = true
            let outcome = try await send(was, text)
            unsure = false
            switch outcome {
            case .saved: was = text
            case let .changed(now): if now == text { was = now } else { theirs = now }
            }
        }
    }

    func settle(mine keep: Bool) {
        guard let theirs else { return }
        (was, self.theirs) = (theirs, nil)
        if !keep { mine = theirs }
    }

    enum Outcome { case saved, changed(String) }
}
