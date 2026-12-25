import ShedFFI
import SwiftUI

struct PatchView: View {
    let files: [FileRuns]
    let line: Action?
    let file: Action?
    let act: (Action) -> Void

    var body: some View {
        ForEach(Array(files.enumerated()), id: \.offset) { _, leaf in
            LeafView(leaf: leaf, line: line, file: file, act: act)
        }
    }
}

private struct LeafView: View {
    let leaf: FileRuns
    let line: Action?
    let file: Action?
    let act: (Action) -> Void

    var body: some View {
        DisclosureGroup {
            if let note = leaf.note { Text(note).font(.caption).foregroundStyle(Tone.muted) }
            if let file {
                Button { act(actionOnFile(action: file, path: leaf.path)) } label: {
                    Label(file.name, systemImage: leaf.seen ? "checkmark.square.fill" : "square")
                }
                .font(.footnote.weight(.medium))
                .accessibilityAddTraits(leaf.seen ? .isSelected : [])
            }
            ForEach(Array(leaf.runs.enumerated()), id: \.offset) { _, run in
                DiffLines(path: leaf.path, lines: run.lines, saying: "Write about this line", ask: say)
                    .listRowInsets(EdgeInsets())
                ForEach(Array(run.marks.enumerated()), id: \.offset) { MarkView(mark: $1, act: act) }
            }
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack {
                    if leaf.seen {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(Tone.ok).accessibilityLabel("Viewed")
                    }
                    Text(leaf.path).lineLimit(1).truncationMode(.head).foregroundStyle(leaf.seen ? Tone.muted : Tone.fg)
                    Spacer()
                    Text("+\(leaf.additions)").foregroundStyle(Tone.plus)
                    Text("-\(leaf.deletions)").foregroundStyle(Tone.minus)
                }
                if leaf.stale { Text("Changed since you viewed it").font(.caption).foregroundStyle(Tone.warn) }
            }
            .font(.footnote.weight(.medium))
        }
        .swipeActions(edge: .trailing) {
            if let file {
                Button(leaf.seen ? "Not viewed" : file.name, systemImage: leaf.seen ? "eye.slash" : "eye") {
                    act(actionOnFile(action: file, path: leaf.path))
                }
                .tint(Tone.primary)
            }
        }
    }

    private var say: ((Line) -> Void)? {
        line.map { action in { act(actionOnLine(action: action, path: leaf.path, line: $0)) } }
    }
}

private struct MarkView: View {
    let mark: Remark
    let act: (Action) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(mark.by).fontWeight(.medium)
                Text(mark.side).foregroundStyle(mark.draft ? Tone.warn : Tone.faint)
            }
            .font(.caption)
            MessageView(text: mark.text)
            HStack(spacing: 8) {
                ForEach(Array(mark.actions.enumerated()), id: \.offset) { _, action in
                    Button(action.name, role: action.tone == .bad ? .destructive : nil) { act(action) }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
            }
        }
        .padding(.vertical, 4)
    }
}
