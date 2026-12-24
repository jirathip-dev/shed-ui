import ShedFFI
import SwiftUI

struct ChangesView: View {
    let thread: String
    var item: UInt64?
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var scope = DiffScope.working
    @State private var files: [File]?
    @State private var folded: Set<String> = []
    @State private var message = ""
    @State private var busy = false

    private enum Reach { case commit, push, pullRequest }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if item == nil {
                        Picker("Changes", selection: $scope) {
                            Text("Uncommitted").tag(DiffScope.working)
                            Text("Whole branch").tag(DiffScope.branch)
                        }
                        .pickerStyle(.segmented)
                    }
                    if let files {
                        if files.isEmpty {
                            ContentUnavailableView("No changes", systemImage: "checkmark.circle").padding(.top, 60)
                        }
                        ForEach(files, id: \.path) { section($0) }
                    } else {
                        ProgressView().frame(maxWidth: .infinity).padding(.top, 60)
                    }
                }
                .padding(16)
            }
            .background(Tone.bg)
            .safeAreaInset(edge: .bottom) { if item == nil { shipBar } }
            .navigationTitle(item == nil ? model.git?.branch ?? "Changes" : "What this changed")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
        }
        .task(id: scope) { await load() }
        .onAppear {
            let title = model.conversation?.thread.title ?? ""
            message = title.hasSuffix("…") ? String(title.dropLast()) : title
        }
    }

    private func section(_ file: File) -> some View {
        let open = !folded.contains(file.path)
        return VStack(alignment: .leading, spacing: 6) {
            Button {
                if folded.remove(file.path) == nil { folded.insert(file.path) }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Text(file.path).lineLimit(1).truncationMode(.head)
                    Spacer()
                    Text("+\(file.additions)").foregroundStyle(Tone.ok)
                    Text("-\(file.deletions)").foregroundStyle(Tone.bad)
                }
                .font(.footnote.weight(.medium))
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            if open {
                if let note = file.note { Text(note).font(.caption).foregroundStyle(Tone.muted) }
                if !file.lines.isEmpty { DiffLines(path: file.path, lines: file.lines) { quote(file.path, $0) } }
            }
        }
    }

    @ViewBuilder private var shipBar: some View {
        let done = model.conversation?.thread.pullRequest != nil
        if let git = model.git, git.repo, unfinished(git: git, pullRequest: done) {
            let changed = !git.files.isEmpty
            VStack(spacing: 10) {
                TextField("What changed", text: $message, axis: .vertical)
                    .lineLimit(1 ... 4)
                    .padding(10)
                    .background(Tone.card, in: .rect(cornerRadius: 10))
                    .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
                HStack {
                    if changed { Button("Commit") { ship(.commit) }.buttonStyle(.bordered) }
                    if git.remote != nil {
                        Button(changed ? "Commit & push" : "Push") { ship(.push) }.buttonStyle(.bordered)
                        if !done { Button("Open PR") { ship(.pullRequest) }.buttonStyle(.borderedProminent) }
                    }
                    if busy { ProgressView() }
                }
                .font(.subheadline.weight(.medium))
                .disabled(busy || (changed && message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty))
            }
            .padding(12)
            .background(.bar)
        }
    }

    private func quote(_ path: String, _ line: Line) {
        let place = "@\(path):\(line.new ?? line.old ?? 0) "
        let said = model.drafts[thread] ?? ""
        model.drafts[thread] = said.isEmpty || said.hasSuffix(" ") ? said + place : "\(said) \(place)"
        dismiss()
    }

    private func load() async {
        files = nil
        await model.refreshGit()
        let command = item.map { Command.git(.turnDiff(thread: thread, item: $0)) } ?? .git(.diff(thread: thread, scope: scope))
        if case let .text(text)? = await model.ask(command), !Task.isCancelled {
            files = diffFiles(text: text)
        } else if !Task.isCancelled {
            files = []
        }
    }

    private func ship(_ reach: Reach) {
        busy = true
        Task {
            defer { busy = false }
            if model.git?.files.isEmpty == false {
                guard await model.ship(.git(.commit(thread: thread, message: message))) else { return }
            }
            if reach != .commit {
                guard await model.ship(.git(.push(thread: thread))) else { return }
            }
            if reach == .pullRequest {
                let parts = message.split(separator: "\n", maxSplits: 1).map(String.init)
                let command = Command.git(.pullRequest(thread: thread, title: parts.first ?? "", body: parts.dropFirst().first ?? ""))
                guard await model.ship(command) else { return }
            }
            await load()
        }
    }
}
