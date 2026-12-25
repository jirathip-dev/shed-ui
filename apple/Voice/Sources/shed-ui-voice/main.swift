import Foundation
import Voice

struct Said: Encodable {
    let kind: String
    var text: String?
    var amount: Double?
    var at: Int?
    var long: Int?
}

struct Named: Encodable {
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

func microphones() -> [String] { option("--microphones")?.split(separator: "\n").map(String.init) ?? [] }

func listen() async {
    let source = option("--file").map { Source.file(URL(filePath: $0)) } ?? .microphone
    let ears = Ears(source, language: option("--language") ?? "", microphones: microphones())
    Task.detached {
        while let line = readLine() {
            if let words = try? JSONDecoder().decode([String].self, from: Data(line.utf8)) { ears.expect(words) }
        }
        ears.stop()
    }
    await pass(ears.listen())
}

func record() async {
    guard let place = option("--to") else { return tell(Said(kind: "failed", text: "Say where to with --to")) }
    let tape = Tape(to: URL(filePath: place), microphones: microphones())
    Task.detached {
        while readLine() != nil {}
        tape.stop()
    }
    await pass(tape.record())
}

func pass(_ stream: AsyncThrowingStream<Heard, Error>) async {
    do {
        for try await heard in stream {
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
    mouth.read(text, rate: option("--rate").flatMap(Float.init) ?? 1) { at, long in
        tell(Said(kind: "word", amount: mouth.progress, at: at, long: long))
    } ended: {
        order.finish()
    }
    for await line in orders {
        switch line {
        case "pause": mouth.pause()
        case "resume": mouth.resume()
        case let order where order.hasPrefix("from "): Int(order.dropFirst(5)).map(mouth.jump)
        default: Float(line).map(mouth.change)
        }
    }
    mouth.stop()
    tell(Said(kind: "done"))
}

switch CommandLine.arguments.dropFirst().first {
case "listen": await listen()
case "record": await record()
case "speak": await speak()
case "microphones": tell(Inlet.all().map { Named(id: $0.id, name: $0.name) })
case "languages":
    let known = await Ears.languages()
    tell(known.map { Named(id: $0.identifier(.bcp47), name: Locale.current.localizedString(forIdentifier: $0.identifier) ?? $0.identifier) })
default: tell(Said(kind: "failed", text: "Say listen, record, speak, microphones or languages"))
}
