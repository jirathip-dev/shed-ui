import ShedFFI
import SwiftUI

enum Follow: String, CaseIterable {
    case steer, queue
}

enum Calls: String, CaseIterable {
    case all, failed, none, zen

    static let key = "calls"
    static var now: Noise { (UserDefaults.standard.string(forKey: key).flatMap(Self.init) ?? .all).noise }

    private var noise: Noise {
        switch self {
        case .all: .all
        case .failed: .failed
        case .none: .quiet
        case .zen: .zen
        }
    }
}

struct QueueView: View {
    let conversation: Conversation
    let attachments: Attachments
    @Environment(Model.self) private var model

    private var id: String { conversation.thread.id }

    var body: some View {
        if !conversation.queued.isEmpty, !conversation.thread.status.busy {
            HStack {
                Text("Paused. These wait until you go on.").foregroundStyle(Tone.muted)
                Spacer()
                Button("Resume") { model.tell(.thread(.resume(thread: id))) }.fontWeight(.medium)
            }
            .font(.footnote)
            .padding(.horizontal, 10)
        }
        ForEach(lines) { line in
            HStack {
                Image(systemName: "clock").foregroundStyle(Tone.faint)
                Text(line.text.isEmpty ? "Attachments" : line.text).lineLimit(1)
                Spacer()
                Menu("Waiting message", systemImage: "ellipsis") {
                    Button("Send now", systemImage: "arrow.up") { tell(line) { .hurry(thread: id, index: $0, key: line.key) } }
                    Button("Edit", systemImage: "pencil") { edit(line) }.disabled(!draft.isEmpty || !attachments.items.isEmpty)
                    Button("Remove", systemImage: "xmark", role: .destructive) { tell(line) { .unqueue(thread: id, index: $0, key: line.key) } }
                }
                .labelStyle(Reachable())
                .padding(-10)
                .disabled(!line.sure)
            }
            .font(.footnote)
            .padding(10)
            .background(Tone.message, in: .rect(cornerRadius: 12))
        }
    }

    private struct Line: Identifiable {
        let index: UInt32
        let key: UInt64?
        let text: String
        let twin: Int
        let twins: Int
        var id: String { key.map { "\($0)" } ?? "\(twin) \(twins) \(text)" }
        /// Without a key, one of several equal texts cannot be told from the others once one of them goes.
        var sure: Bool { key != nil || twins == 1 }
    }

    private var lines: [Line] { lines(of: conversation) }

    private func lines(of conversation: Conversation) -> [Line] {
        let keys = conversation.keys
        let twins = Dictionary(grouping: conversation.queued) { $0 }
        var seen: [String: Int] = [:]
        return conversation.queued.enumerated().map { at, text in
            defer { seen[text, default: 0] += 1 }
            let (key, twin) = (at < keys.count ? keys[at] : nil, seen[text, default: 0])
            return Line(index: UInt32(at), key: key, text: text, twin: twin, twins: twins[text]?.count ?? 1)
        }
    }

    /// Where the message waits now. A service that gives no keys only knows the place, and that changes when an earlier one goes.
    private func place(of line: Line) -> UInt32? {
        guard line.key == nil else { return line.index }
        guard line.sure, let latest = model.conversation, latest.thread.id == id else { return nil }
        return lines(of: latest).first { $0.id == line.id }?.index
    }

    private func tell(_ line: Line, _ call: (UInt32) -> ThreadCall) {
        guard let place = place(of: line) else { return }
        model.tell(.thread(call(place)))
    }

    private var draft: String { model.drafts[id] ?? "" }

    private func edit(_ line: Line) {
        Task {
            guard let place = place(of: line),
                case let .prompt(text, files)? = await model.ask(.thread(.unqueue(thread: id, index: place, key: line.key)))
            else { return }
            model.drafts[id] = text + (draft.isEmpty ? "" : "\n\n\(draft)")
            attachments.restore(files.map { Attached(name: uploadName(upload: $0), picture: nil, upload: $0) })
        }
    }
}

struct LetterRow: View {
    let letter: Waiting
    @Environment(Model.self) private var model

    private var text: String {
        let text = letter.text ?? ""
        return text.isEmpty ? letter.files.joined(separator: ", ") : text
    }

    private var symbol: String {
        if letter.refused != nil { return "exclamationmark.triangle" }
        return letter.canComeBack ? "wifi.slash" : "arrow.up.circle"
    }

    var body: some View {
        HStack {
            Image(systemName: symbol)
                .foregroundStyle(letter.refused == nil ? Tone.faint : Tone.bad)
            VStack(alignment: .leading, spacing: 2) {
                Text(text).lineLimit(2)
                Text(letter.says)
                    .font(.caption)
                    .foregroundStyle(letter.refused == nil ? Tone.muted : Tone.bad)
            }
            Spacer()
            Menu("Kept message", systemImage: "ellipsis") {
                Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = letter.text }
                if letter.canComeBack {
                    Button("Remove", systemImage: "xmark", role: .destructive) { model.takeBack(letter) }
                }
            }
            .labelStyle(Reachable())
            .padding(-10)
        }
        .font(.footnote)
        .padding(10)
        .background(Tone.message, in: .rect(cornerRadius: 12))
    }
}

extension Status {
    var busy: Bool { self != .idle && self != .failed }
}
