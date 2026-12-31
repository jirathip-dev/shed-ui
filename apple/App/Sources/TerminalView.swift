import ShedFFI
import SwiftUI

struct TerminalView: View {
    let thread: String
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name: String?
    @State private var me = UUID()
    @State private var typed = AsyncStream.makeStream(of: Command.self)
    @State private var size = CGSize.zero
    @State private var control = false
    @State private var past: Past?

    private struct Past: Identifiable {
        let id = UUID()
        let text: String
    }

    private static let font = UIFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
    private static let cell = CGSize(width: ("M" as NSString).size(withAttributes: [.font: font]).width, height: 15)

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                screen
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                    .background(KeyCatcher(text: type, backspace: { press("backspace") }))
                keys
            }
            .background(Tone.bg)
            .navigationTitle("Terminal")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                ToolbarItem(placement: .topBarTrailing) { shells }
            }
        }
        .interactiveDismissDisabled()
        .sheet(item: $past) { PastView(text: $0.text) }
        .task { await start() }
        .task {
            for await command in typed.stream { await model.ask(command) }
        }
        .task(id: size) {
            try? await Task.sleep(for: .milliseconds(200))
            if !Task.isCancelled { fit() }
        }
        .onDisappear { model.watch(nil, on: me) }
    }

    private var screen: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let screen = model.screen {
                    ForEach(Array(screen.lines.enumerated()), id: \.offset) { index, cells in
                        let cursor = index == Int(screen.cursorRow) ? Int(screen.cursorCol) : nil
                        Text(TerminalLine.text(cells, cursor: cursor)).lineLimit(1).frame(height: Self.cell.height)
                    }
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(.top, 60)
                }
            }
            .font(Font(Self.font))
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .defaultScrollAnchor(.bottom)
        .frame(maxHeight: .infinity)
    }

    private var keys: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                Button("ctrl") { control.toggle() }.tint(control ? Tone.primary : Tone.muted)
                ForEach(["esc", "tab", "up", "down", "left", "right", "enter"], id: \.self) { key in
                    let arrows = ["up": "arrow.up", "down": "arrow.down", "left": "arrow.left", "right": "arrow.right", "enter": "return"]
                    Button { press(key) } label: {
                        if let symbol = arrows[key] { Image(systemName: symbol).accessibilityLabel(key) } else { Text(key) }
                    }
                }
                Button("paste") { if let text = UIPasteboard.general.string { send(text) } }
            }
            .buttonStyle(.bordered)
            .tint(Tone.muted)
            .font(.footnote.monospaced())
            .padding(8)
        }
        .scrollIndicators(.hidden)
    }

    private var shells: some View {
        Menu("Shells", systemImage: "plus.square.on.square") {
            ForEach(Array((model.conversation?.terminals ?? []).enumerated()), id: \.element) { index, shell in
                Button("Terminal \(index + 1)", systemImage: shell == name ? "checkmark" : "terminal") { show(shell) }
            }
            Button("New terminal", systemImage: "plus") { Task { await open() } }
            if !scripts.isEmpty {
                Section("Scripts") {
                    ForEach(scripts, id: \.name) { script in
                        Button(script.name, systemImage: "play") { Task { await run(script) } }
                    }
                }
            }
            if let name {
                Button("Earlier output", systemImage: "clock.arrow.circlepath") { Task { await recall(name) } }
            }
            Button("Copy screen", systemImage: "doc.on.doc") {
                let lines = model.screen?.lines.map { $0.map(\.text).joined() } ?? []
                UIPasteboard.general.string = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            }
            if let name {
                Button("Close terminal", systemImage: "xmark", role: .destructive) {
                    Task {
                        await model.ask(.terminal(.close(terminal: name)))
                        dismiss()
                    }
                }
            }
        }
    }

    private func start() async {
        model.viewer = me
        if let first = model.conversation?.terminals.first { show(first) } else { await open() }
    }

    private func open() async {
        if case let .terminal(terminal)? = await model.ask(.terminal(.open(thread: thread))) { show(terminal) }
    }

    private func recall(_ terminal: String) async {
        if case let .text(text)? = await model.ask(.terminal(.scrollback(terminal: terminal))) {
            past = Past(text: text.trimmingCharacters(in: .whitespacesAndNewlines))
        }
    }

    private var scripts: [Script] {
        let project = model.snapshot?.projects.first { $0.id == model.conversation?.thread.project }
        return project.map { projectScripts(project: $0) } ?? []
    }

    private func run(_ script: Script) async {
        if case let .terminal(terminal)? = await model.ask(.terminal(.run(thread: thread, name: script.name))) { show(terminal) }
    }

    private func show(_ shell: String) {
        name = shell
        model.watch(shell, on: me)
        fit()
    }

    private func fit() {
        guard let name, size.width > 0 else { return }
        let cols = UInt16(max(10, (size.width - 16) / Self.cell.width))
        let rows = UInt16(max(2, size.height / Self.cell.height))
        typed.continuation.yield(.terminal(.resize(terminal: name, rows: rows, cols: cols)))
    }

    private func type(_ text: String) {
        if text == "\n" {
            press("enter")
        } else if control, let letter = text.lowercased().first, letter.isLetter {
            control = false
            press("ctrl-\(letter)")
        } else {
            send(text)
        }
    }

    private func send(_ text: String) {
        if let name { typed.continuation.yield(.terminal(.write(terminal: name, text: text))) }
    }

    private func press(_ key: String) {
        if let name { typed.continuation.yield(.terminal(.press(terminal: name, keys: [key]))) }
    }
}

struct PastView: View {
    let text: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(text.split(separator: "\n", omittingEmptySubsequences: false).enumerated()), id: \.offset) { _, line in
                        Text(line.isEmpty ? " " : line)
                    }
                }
                .font(.caption.monospaced())
                .textSelection(.enabled)
                .padding(12)
            }
            .defaultScrollAnchor(.bottom)
            .background(Tone.bg)
            .modifier(Fading())
            .navigationTitle("Earlier output")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                ToolbarItem(placement: .topBarTrailing) { ShareLink(item: text) }
            }
        }
    }
}

enum TerminalLine {
    private static let palette: [UInt32] = [
        0x3F3F46, 0xE54B4B, 0x22A06B, 0xC48A12, 0x3B82F6, 0xA855F7, 0x069FB8, 0xA1A1AA,
        0x71717A, 0xF87171, 0x34D399, 0xEAB308, 0x60A5FA, 0xC084FC, 0x22D3EE, 0xD4D4D8,
    ]

    static func colour(_ text: String?) -> Color? {
        guard let text else { return nil }
        if text.hasPrefix("#") { return UInt32(text.dropFirst(), radix: 16).map { Color(uiColor: Tone.rgb($0)) } }
        guard let index = UInt32(text), index < 256 else { return nil }
        let level = { (v: UInt32) in v == 0 ? 0 : v * 40 + 55 }
        let hex: UInt32 = switch index {
        case 0 ..< 16: palette[Int(index)]
        case 16 ..< 232: level((index - 16) / 36) << 16 | level((index - 16) / 6 % 6) << 8 | level((index - 16) % 6)
        default: (index - 232) * 0x0A0A0A + 0x080808
        }
        return Color(uiColor: Tone.rgb(hex))
    }

    static func text(_ cells: [Cell], cursor: Int?) -> AttributedString {
        var out = AttributedString()
        for cell in cells {
            var piece = AttributedString(cell.text)
            let (fg, bg) = (colour(cell.fg), colour(cell.bg))
            piece.foregroundColor = cell.inverse ? bg ?? Tone.bg : fg ?? Tone.fg
            piece.backgroundColor = cell.inverse ? fg ?? Tone.fg : bg
            if cell.bold { piece.inlinePresentationIntent = .stronglyEmphasized }
            out += piece
        }
        if let cursor {
            let short = cursor + 1 - out.characters.count
            if short > 0 { out += AttributedString(String(repeating: " ", count: short)) }
            let from = out.index(out.startIndex, offsetByCharacters: cursor)
            let to = out.index(afterCharacter: from)
            out[from ..< to].backgroundColor = Tone.fg
            out[from ..< to].foregroundColor = Tone.bg
        }
        return out.characters.isEmpty ? AttributedString(" ") : out
    }
}

struct KeyCatcher: UIViewRepresentable {
    let text: (String) -> Void
    let backspace: () -> Void

    func makeUIView(context _: Context) -> Catcher {
        let view = Catcher()
        (view.text, view.backspace) = (text, backspace)
        Task { view.becomeFirstResponder() }
        return view
    }

    func updateUIView(_ view: Catcher, context _: Context) {
        (view.text, view.backspace) = (text, backspace)
    }

    final class Catcher: UIView, UIKeyInput {
        var text: (String) -> Void = { _ in }
        var backspace: () -> Void = {}
        var autocorrectionType = UITextAutocorrectionType.no
        var autocapitalizationType = UITextAutocapitalizationType.none
        var smartQuotesType = UITextSmartQuotesType.no
        var smartDashesType = UITextSmartDashesType.no
        var hasText: Bool { true }

        override var canBecomeFirstResponder: Bool { true }

        func insertText(_ typed: String) {
            text(typed)
        }

        func deleteBackward() {
            backspace()
        }
    }
}
