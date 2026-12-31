import ShedFFI
import SwiftUI

extension Row {
    var shortened: Row {
        if case let .note(id, _) = self { .note(id: id, text: cardText().above) } else { self }
    }

    var key: String {
        switch self {
        case let .user(id, _, _, _): "u\(id)"
        case let .assistant(id, _): "a\(id)"
        case let .worked(id, _, _): "w\(id)"
        case let .tools(id, _, _, _, _): "t\(id)"
        case let .plan(id, _): "p\(id)"
        case let .note(id, _): "n\(id)"
        case let .chart(id, _): "c\(id)"
        case let .sketch(id, _): "k\(id)"
        case let .applet(id, _): "v\(id)"
        }
    }
}

struct RowView: View, Equatable {
    let row: Row
    let cwd: String
    /// What the agent does now, when this row is where it shows.
    var doing: Doing?
    let toggle: (UInt64) -> Void

    nonisolated static func == (a: Self, b: Self) -> Bool {
        a.row == b.row && a.cwd == b.cwd && a.doing == b.doing
    }

    var body: some View {
        switch row {
        case let .user(id, at, text, files):
            SaidView(id: id, at: at, text: text, files: files)
        case let .assistant(id, text):
            VStack(alignment: .leading, spacing: 6) {
                MessageView(text: text, id: id)
                // the line stands where the buttons will be, so nothing moves when they come
                ZStack(alignment: .leading) {
                    Text(verbatim: " ").font(.footnote).hidden()
                    AnswerTools(id: id, text: text)
                        .opacity(doing == nil ? 1 : 0)
                        .disabled(doing != nil)
                        .accessibilityHidden(doing != nil)
                    if let doing { StepLine(doing) }
                }
            }
        case let .worked(id, label, open):
            Button { toggle(id) } label: {
                VStack(alignment: .leading, spacing: 8) {
                    FoldLabel(text: label, open: open)
                    Divider()
                }
            }
            .buttonStyle(.plain)
        case let .tools(id, label, tools, open, _):
            VStack(alignment: .leading, spacing: 8) {
                Button { toggle(id) } label: {
                    StepLine(
                        icon: doing?.icon ?? ToolView.symbol(tools.first?.kind ?? ""),
                        text: doing?.text ?? label.replacing("\(cwd)/", with: ""),
                        glows: doing?.glows ?? false, open: open, failed: doing == nil && tools.contains { $0.status == "failed" }
                    )
                }
                .buttonStyle(.plain)
                if open {
                    ForEach(Array(tools.enumerated()), id: \.offset) { _, tool in
                        ToolView(tool: tool, cwd: cwd).padding(.leading, tools.contains { $0.call == tool.parent } ? 18 : 0)
                    }
                        .padding(.leading, 14)
                }
            }
        case let .plan(_, steps):
            PlanView(steps: steps)
        case let .note(_, text):
            Text(text).font(.caption).foregroundStyle(Tone.muted)
        case let .chart(_, chart):
            GraphView(graph: chart)
        case let .sketch(_, sketch):
            SketchView(sketch: sketch)
        case let .applet(_, applet):
            AppletView(applet: applet)
        }
    }
}

struct SaidView: View {
    let id: UInt64
    let at: UInt64
    let text: String
    let files: [String]
    @Environment(Model.self) private var model
    @State private var changes = false
    @State private var rewinding = false

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            ForEach(files, id: \.self) { SentFile(upload: $0) }
            if !text.isEmpty {
                Text(named(text))
                    .tint(Tone.info)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(Tone.message, in: .rect(cornerRadius: 16))
                    .contentShape(.contextMenuPreview, .rect(cornerRadius: 16))
                    .contextMenu { choices }
            }
            HStack(spacing: 4) {
                Text(since(now: now(), then: at))
                Menu("Message", systemImage: "ellipsis") { choices }.labelStyle(Reachable()).padding(.vertical, -8).padding(.trailing, -10)
            }
            .font(.caption2)
            .foregroundStyle(Tone.faint)
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, 48)
        .sheet(isPresented: $changes) {
            if let thread = model.current { ChangesView(thread: thread, item: id).modifier(SheetTrouble()) }
        }
        .confirmationDialog("Go back to before this message?", isPresented: $rewinding, titleVisibility: .visible) {
            Button("Files only") { rewind(forget: false) }
            Button("Files and conversation", role: .destructive) { rewind(forget: true) }
        } message: {
            Text("Changes made since are undone. With the conversation, this message and all after it go too.")
        }
    }

    private func rewind(forget: Bool) {
        guard let thread = model.current else { return }
        Task {
            guard await model.ship(.git(.rewind(thread: thread, item: id, forget: forget))) else { return }
            if forget, (model.drafts[thread] ?? "").isEmpty {
                model.drafts[thread] = text
            }
            model.notice = forget ? "The conversation is back to before that message" : "The files are back"
        }
    }

    @ViewBuilder private var choices: some View {
        Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
        Button("What this changed", systemImage: "plus.forwardslash.minus") { changes = true }
        Button("Go back to before this", systemImage: "arrow.uturn.backward") { rewinding = true }
    }
}

struct FoldLabel: View {
    let text: String
    let open: Bool

    var body: some View {
        HStack(spacing: 5) {
            Text(text).lineLimit(1)
            Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
        }
        .font(.footnote)
        .foregroundStyle(Tone.muted)
        .contentShape(.rect)
    }
}

struct ToolView: View {
    let tool: Tool
    let cwd: String

    static func symbol(_ kind: String) -> String {
        switch kind {
        case "read": "doc.text"
        case "edit", "move": "pencil"
        case "delete": "trash"
        case "execute": "terminal"
        case "search", "fetch": "magnifyingglass"
        default: "sparkle"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 7) {
                Image(systemName: Self.symbol(tool.kind))
                    .foregroundStyle(tool.status == "failed" ? Tone.bad : toolEnded(tool: tool) ? Tone.faint : Tone.info)
                Text(tool.name(in: cwd)).lineLimit(2)
                if let code = tool.exit, code != 0 {
                    Text("exit \(code)").foregroundStyle(Tone.bad)
                }
            }
            .font(.footnote)
            .foregroundStyle(Tone.muted)
            if tool.kind == "execute", !tool.detail.isEmpty, tool.detail != tool.title {
                CodeView(name: "sh", code: tool.detail)
            }
            if !tool.output.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    if let cut = toolLeftOut(tool: tool) { Text(cut).font(.caption).foregroundStyle(Tone.faint) }
                    CodeView(name: "", code: tool.output)
                }
            }
            if let edit = tool.edit {
                let path = edit.path.replacing("\(cwd)/", with: "")
                DiffLines(path: path, lines: Array(editLines(before: edit.before, after: edit.after).prefix(400)))
            }
        }
    }
}

struct PlanView: View {
    let steps: [Step]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Plan").fontWeight(.medium)
                Spacer()
                Text("\(steps.count { $0.status == "completed" })/\(steps.count)").foregroundStyle(Tone.faint)
            }
            ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
                Label {
                    Text(step.text).foregroundStyle(step.status == "completed" ? Tone.muted : Tone.fg)
                } icon: {
                    switch step.status {
                    case "completed": Image(systemName: "checkmark").foregroundStyle(Tone.ok)
                    case "in_progress": Image(systemName: "circle.fill").imageScale(.small).foregroundStyle(Tone.info)
                    default: Image(systemName: "circle").imageScale(.small).foregroundStyle(Tone.faint)
                    }
                }
            }
        }
        .font(.footnote)
        .padding(12)
        .modifier(Raised())
    }
}
