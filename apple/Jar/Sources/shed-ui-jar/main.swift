import Foundation
import Jar

struct Said: Encodable {
    let kind: String
    var text: String?
    var access: Bool?
    var browsers: [Found]?
    var cookies: [Cookie]?
    var skipped: Int?
}

func tell(_ said: Said) {
    guard let line = try? JSONEncoder().encode(said) else { return }
    FileHandle.standardOutput.write(line + [10])
}

let home = Home(ProcessInfo.processInfo.environment["HOME"].map { URL(filePath: $0) } ?? .homeDirectory)
let given = Array(CommandLine.arguments.dropFirst())
switch (given.first, given.count) {
case ("list", 1): tell(Said(kind: "browsers", browsers: home.browsers()))
case ("take", 3):
    do {
        let taken = try home.cookies(of: given[1], given[2])
        tell(Said(kind: "cookies", cookies: taken.cookies, skipped: taken.skipped))
    } catch {
        tell(Said(kind: "failed", text: error.localizedDescription, access: (error as? Trouble)?.access))
    }
default: tell(Said(kind: "failed", text: "list | take BROWSER PROFILE"))
}
