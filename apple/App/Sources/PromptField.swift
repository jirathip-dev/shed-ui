import ShedFFI
import SwiftUI

struct PromptField: View {
    let name: String
    let label: String
    @Binding var text: String
    let place: String?
    var commands: [Named] = []
    let attachments: Attachments
    let lines: ClosedRange<Int>
    @Environment(Model.self) private var model
    @State private var offers: [Offer] = []
    @State private var left = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !offers.isEmpty { list }
            if holdsKey(text: text), !left { keyBar }
            TextField(label, text: $text, axis: .vertical).lineLimit(lines).accessibilityLabel(name)
        }
        .task(id: text) { await suggest() }
        .onChange(of: text, shorten)
        .onChange(of: text.isEmpty) { left = false }
    }

    private var keyBar: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label("This looks like a key. The conversation would keep it.", systemImage: "lock")
            HStack {
                Button("Put it in a private file") { hide() }.buttonStyle(.bordered)
                Button("Leave it") { left = true }
            }
        }
        .font(.footnote)
        .foregroundStyle(Tone.muted)
    }

    private func hide() {
        let before = text
        let thread = place.flatMap { place in model.snapshot?.threads.contains { $0.id == place } == true ? place : nil }
        Task {
            if case let .text(hidden)? = await model.ask(.write(.hide(thread: thread, text: before))), text == before { text = hidden }
        }
    }

    private var list: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(offers, id: \.text) { offer in
                    Button { accept(offer) } label: {
                        HStack(spacing: 8) {
                            Image(systemName: symbol(offer.kind)).foregroundStyle(Tone.faint).frame(width: 18)
                            VStack(alignment: .leading) {
                                Text(offer.name).font(.footnote.weight(.medium)).lineLimit(1)
                                if offer.about != offer.name, !offer.about.isEmpty {
                                    Text(offer.about).font(.caption2).foregroundStyle(Tone.faint).lineLimit(1).truncationMode(.middle)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 6)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .frame(maxHeight: 180)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func symbol(_ kind: OfferKind) -> String {
        switch kind {
        case .file: "doc"
        case .command: "terminal"
        case .thread: "bubble.left"
        case .project: "folder"
        case .model: "sparkle"
        case .pull: "arrow.triangle.pull"
        }
    }

    private var mark: (sign: Character, word: String)? {
        let last = text.split(omittingEmptySubsequences: false, whereSeparator: \.isWhitespace).last ?? ""
        guard let sign = last.first, "@#$/".contains(sign), sign != "/" || last.count == text.count || last.count > 1 else { return nil }
        let within = sign == "/" && last.count != text.count
        return (within ? "$" : sign, String(last.dropFirst()))
    }

    private func suggest() async {
        guard let mark, let place else {
            offers = []
            return
        }
        if "/$".contains(mark.sign) {
            let word = mark.word.lowercased()
            let fitting = commands.filter {
                let id = $0.id.trimmingPrefix("/").lowercased()
                return word.isEmpty || (mark.sign == "/" ? id.contains(word) : id.hasPrefix(word))
            }
            offers = fitting.prefix(12).map {
                let name = "/" + $0.id.trimmingPrefix("/")
                return Offer(kind: .command, name: name, about: $0.name, text: name)
            }
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        let found = try? await model.attempt(.files(.mention(thread: place, pulls: mark.sign == "#", query: mark.word)))
        guard !Task.isCancelled else { return }
        if case let .offers(all)? = found { offers = all } else { offers = [] }
    }

    private func accept(_ offer: Offer) {
        guard let mark else { return }
        text = text.dropLast(mark.word.count + 1) + offer.text + " "
        offers = []
    }

    private func shorten(from old: String, to new: String) {
        guard new.utf8.count > old.utf8.count, isLongPaste(text: new) else { return }
        let start = zip(old, new).prefix { $0 == $1 }.count
        let end = zip(old.dropFirst(start).reversed(), new.dropFirst(start).reversed()).prefix { $0 == $1 }.count
        let pasted = String(new.dropFirst(start).dropLast(end))
        guard isLongPaste(text: pasted) else { return }
        text = old
        let name = pastedName(taken: attachments.items.map(\.name))
        Task { await attachments.add(name: name, bytes: Data(pasted.utf8), to: model) }
    }
}
