import AppKit

struct Said: Encodable {
    let kind: String
    var text: String?
    var screen: Bool?
    var words: Bool?
    var windows: [Seen]?
    var files: [String]?
}

func tell(_ said: Said) {
    guard let line = try? JSONEncoder().encode(said) else { return }
    FileHandle.standardOutput.write(line + [10])
}

func option(_ name: String) -> String? {
    let given = CommandLine.arguments
    return given.firstIndex(of: name).flatMap { given.indices.contains($0 + 1) ? given[$0 + 1] : nil }
}

func plain(_ name: String) -> String {
    let clean = name.map { $0 == "/" || $0 == ":" || $0.isNewline ? " " : $0 }.prefix(80)
    return String(clean).trimmingCharacters(in: .whitespaces)
}

func take(_ window: Seen) async {
    guard let folder = option("--to").map({ URL(filePath: $0, directoryHint: .isDirectory) }) else {
        return tell(Said(kind: "failed", text: "Say where to with --to"))
    }
    do {
        let place = folder.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        let png = try await picture(of: window.id)
        let words = CommandLine.arguments.contains("--words") ? Words.of(window) : nil
        try FileManager.default.createDirectory(at: place, withIntermediateDirectories: true)
        let name = plain([window.app, window.title].filter { !$0.isEmpty }.joined(separator: " – "))
        let file = place.appending(path: "\(name.isEmpty ? "Window" : name).png")
        try png.write(to: file)
        var files = [file.path(percentEncoded: false)]
        if let words {
            let text = place.appending(path: "\(name.isEmpty ? "Window" : name).txt")
            try "App: \(window.app)\nWindow: \(window.title)\n\n\(words)\n".write(to: text, atomically: true, encoding: .utf8)
            files.append(text.path(percentEncoded: false))
        }
        if CommandLine.arguments.contains("--sound") { NSSound(named: "Tink")?.play() }
        tell(Said(kind: "taken", files: files))
    } catch {
        tell(Said(kind: "failed", text: error.localizedDescription))
    }
}

func pressed() async {
    let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
    if front == getppid() { return tell(Said(kind: "own")) }
    guard let window = ordered().first(where: { $0.pid == front }) else {
        return tell(Said(kind: "failed", text: "The app in front has no window"))
    }
    await take(window)
}

func may() { tell(Said(kind: "may", screen: CGPreflightScreenCaptureAccess(), words: AXIsProcessTrusted())) }

let given = CommandLine.arguments.dropFirst()
switch given.first {
case "may": may()
case "ask":
    if given.contains("words") {
        _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
    } else {
        _ = CGRequestScreenCaptureAccess()
    }
    may()
case "windows": tell(Said(kind: "windows", windows: ordered()))
case "take":
    if let id = given.dropFirst().first.flatMap(UInt32.init), let window = ordered().first(where: { $0.id == id }) {
        await take(window)
        if given.contains("--sound") { try? await Task.sleep(for: .milliseconds(600)) }
    } else {
        tell(Said(kind: "failed", text: "That window is closed"))
    }
case "watch":
    do {
        try Shortcut(given.dropFirst().first ?? "").listen()
        tell(Said(kind: "watching"))
        Task.detached {
            while readLine() != nil {}
            exit(0)
        }
        NSApplication.shared.setActivationPolicy(.prohibited)
        NSApplication.shared.run()
    } catch {
        tell(Said(kind: "failed", text: error.localizedDescription))
    }
default: tell(Said(kind: "failed", text: "may | ask screen|words | windows | take ID | watch KEYS"))
}
