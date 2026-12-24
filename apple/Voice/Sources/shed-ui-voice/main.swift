import Foundation
import Voice

struct Said: Encodable {
    let kind: String
    var text: String?
    var amount: Double?
}

struct Language: Encodable {
    let id: String
    let name: String
}

func tell(_ value: some Encodable) {
    guard let line = try? JSONEncoder().encode(value) else { return }
    FileHandle.standardOutput.write(line + [10])
}

func option(_ name: String) -> String? {
    let given = CommandLine.arguments
    return given.firstIndex(of: name).flatMap { given.indices.contains($0 + 1) ? given[$0 + 1] : nil }
}

func listen() async {
    let source = option("--file").map { Source.file(URL(filePath: $0)) } ?? .microphone
    let ears = Ears(source, language: option("--language") ?? "")
    Task.detached {
        while readLine() != nil {}
        ears.stop()
    }
    do {
        for try await heard in ears.listen() {
            switch heard {
            case .loading: tell(Said(kind: "loading"))
            case .listening: tell(Said(kind: "listening"))
            case let .level(amount): tell(Said(kind: "level", amount: Double(amount)))
            case let .text(text): tell(Said(kind: "text", text: text))
            }
        }
        tell(Said(kind: "done"))
    } catch {
        tell(Said(kind: "failed", text: error.localizedDescription))
    }
}

@MainActor
func speak() async {
    guard let first = readLine(), let text = try? JSONDecoder().decode(String.self, from: Data(first.utf8)) else { return }
    let mouth = Mouth()
    let (orders, order) = AsyncStream<String>.makeStream()
    Task.detached {
        while let line = readLine() { order.yield(line) }
        order.finish()
    }
    mouth.read(text, rate: option("--rate").flatMap(Float.init) ?? 1) { order.finish() }
    let clock = Task {
        while !Task.isCancelled {
            tell(Said(kind: "progress", amount: mouth.progress))
            try? await Task.sleep(for: .milliseconds(250))
        }
    }
    for await line in orders {
        switch line {
        case "pause": mouth.pause()
        case "resume": mouth.resume()
        default: Float(line).map(mouth.change)
        }
    }
    clock.cancel()
    mouth.stop()
    tell(Said(kind: "done"))
}

switch CommandLine.arguments.dropFirst().first {
case "listen": await listen()
case "speak": await speak()
case "languages":
    let known = await Ears.languages()
    tell(known.map { Language(id: $0.identifier(.bcp47), name: Locale.current.localizedString(forIdentifier: $0.identifier) ?? $0.identifier) })
default: tell(Said(kind: "failed", text: "Say listen, speak or languages"))
}
