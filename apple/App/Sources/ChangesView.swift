import ShedFFI
import SwiftUI

struct ChangesView: View {
    let thread: String
    var item: UInt64?
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var source = Source.scope(.working)
    @State private var commits: [Commit] = []
    @State private var noting: Noted?
    @State private var note = ""
    @AppStorage("calm") private var calm = false
    @State private var repo: String?
    @State private var files: [File]?
    @State private var folded: Set<String> = []
    @State private var loading: Set<String> = []
    @State private var round = 0
    @State private var message = ""
    @State private var busy = false
    @State private var writing = false

    private enum Source: Hashable {
        case scope(DiffScope), commit(Commit)
    }

    private struct Noted: Equatable {
        let place: String
    }

    private enum Reach { case commit, push, pullRequest }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if item == nil {
                        Picker("Changes", selection: $source) {
                            Text("Uncommitted").tag(Source.scope(.working))
                            Text("Whole branch").tag(Source.scope(.branch))
                        }
                        .pickerStyle(.segmented)
                        commitMenu
                    }
                    if item == nil, let git = model.git, !git.repos.isEmpty { repoMenu(git) }
                    if let files {
                        if files.isEmpty {
                            ContentUnavailableView("No changes", systemImage: "checkmark.circle").padding(.top, 60)
                        }
                        let left = files.count { $0.left }
                        if left > 0 {
                            Label(unshown(count: UInt32(left)), systemImage: "eye.slash")
                                .font(.footnote.weight(.medium))
                                .foregroundStyle(Tone.warn)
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
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu("More", systemImage: "ellipsis") {
                        Toggle("Hide changes of white space", isOn: $calm)
                        if item == nil, model.git?.upstream == true {
                            Button("Pull new commits", systemImage: "arrow.down") { Task { await pull() } }
                        }
                    }
                }
            }
            .alert("Write about \(noting?.place ?? "")", isPresented: Binding { noting != nil } set: { if !$0 { noting = nil } }) {
                TextField("What about it?", text: $note)
                Button("Add to message") { add() }
                Button("Cancel", role: .cancel) { note = "" }
            }
        }
        .task(id: [source.hashValue, calm.hashValue]) { await load() }
        .onAppear {
            let title = model.conversation?.thread.title ?? ""
            message = title.hasSuffix("…") ? String(title.dropLast()) : title
        }
    }

    private var place: String { repoId(id: thread, name: model.git?.at) }

    private var commitMenu: some View {
        Menu {
            ForEach(commits, id: \.id) { commit in
                Button {
                    source = .commit(commit)
                } label: {
                    Text(commit.title)
                    Text("\(commit.by), \(ago(now: now(), then: commit.at))")
                }
            }
        } label: {
            if case let .commit(commit) = source {
                Label(commit.title, systemImage: "clock").lineLimit(1).font(.footnote.weight(.medium))
            } else {
                Label("One commit", systemImage: "clock").font(.footnote.weight(.medium))
            }
        }
        .task(id: repo) {
            if case let .commits(all)? = try? await model.attempt(.git(.commits(thread: place))) { commits = all }
        }
    }

    private func pull() async {
        guard case let .text(said)? = await model.ask(.git(.pull(thread: place))) else { return }
        model.notice = said
        await load()
    }

    private func repoMenu(_ git: Git) -> some View {
        Menu {
            ForEach(git.repos, id: \.name) { one in
                Button {
                    look(in: one)
                } label: {
                    let name = one.name ?? "This folder"
                    if one.missing {
                        Label("Add \(name)", systemImage: "plus")
                    } else {
                        Label(one.changed == 0 ? name : "\(name) (\(one.changed))", systemImage: one.name == git.at ? "checkmark" : "folder")
                    }
                }
            }
        } label: {
            Label(git.at ?? "This folder", systemImage: "folder").font(.footnote.weight(.medium))
        }
        .accessibilityLabel("Repository")
    }

    private func look(in one: Repo) {
        Task {
            if one.missing {
                guard await model.ship(.git(.join(thread: repoId(id: thread, name: one.name)))) else { return }
            }
            (repo, source) = (one.name, .scope(.working))
            await load()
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
                    if !file.left {
                        Text("+\(file.additions)").foregroundStyle(Tone.plus)
                        Text("-\(file.deletions)").foregroundStyle(Tone.minus)
                    }
                }
                .font(.footnote.weight(.medium))
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            if open {
                if let note = file.note { Text(note).font(.caption).foregroundStyle(Tone.muted) }
                if file.left {
                    Button("Load this file") { fetch(file.path) }.font(.footnote).disabled(loading.contains(file.path))
                }
                if !file.lines.isEmpty { DiffLines(path: file.path, lines: file.lines) { quote(file.path, $0) } }
            }
        }
    }

    @ViewBuilder private var shipBar: some View {
        let one = model.git?.repos.first { $0.name == model.git?.at }
        let done = one.map { $0.pullRequest != nil } ?? (model.conversation?.thread.pullRequest != nil)
        if let git = model.git, git.repo, unfinished(git: git, pullRequest: done) {
            let changed = !git.files.isEmpty
            VStack(spacing: 10) {
                TextField("What changed", text: $message, axis: .vertical)
                    .lineLimit(1 ... 4)
                    .padding(10)
                    .background(Tone.card, in: .rect(cornerRadius: 10))
                    .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
                Button(writing ? "Writing…" : "Write it for me", systemImage: "sparkles") { write() }
                    .font(.footnote)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .disabled(writing || busy)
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
        let repo = item == nil ? model.git?.at.map { "\($0)/" } ?? "" : ""
        let at = if case let .commit(commit) = source, item == nil { " in \(commit.id.prefix(7))" } else { "" }
        noting = Noted(place: "\(repo)\(path):\(line.new ?? line.old ?? 0)\(at)")
    }

    private func add() {
        guard let noting else { return }
        let said = model.drafts[thread] ?? ""
        let gap = said.isEmpty || said.last?.isWhitespace == true ? "" : " "
        let words = note.trimmingCharacters(in: .whitespacesAndNewlines)
        model.drafts[thread] = "\(said)\(gap)`\(noting.place)` \(words.isEmpty ? "" : words + "\n")"
        (self.noting, note) = (nil, "")
        model.notice = "Added to your message"
    }

    private func load() async {
        files = nil
        round += 1
        let now = round
        await model.refreshGit(at: repo)
        let own: GitCall = switch source {
        case let .scope(scope): .diff(thread: place, scope: scope, path: nil)
        case let .commit(commit): .commitDiff(thread: place, commit: commit.id)
        }
        let command = Command.git(item.map { .turnDiff(thread: thread, item: $0) } ?? own)
        if case let .text(text)? = await model.ask(command), !Task.isCancelled, now == round {
            files = diffFiles(text: text, calm: calm)
        } else if !Task.isCancelled, now == round {
            files = []
        }
    }

    private func fetch(_ path: String) {
        guard case let .scope(scope) = source else { return }
        let (asked, from, now) = (place, source, round)
        loading.insert(path)
        Task {
            defer { loading.remove(path) }
            guard case let .text(text)? = await model.ask(.git(.diff(thread: asked, scope: scope, path: path))),
                  asked == place, from == source, now == round,
                  let at = files?.firstIndex(where: { $0.path == path }) else { return }
            let found = [calm, false].lazy.compactMap { calm in
                diffFiles(text: text, calm: calm).first { $0.path == path }
            }.first
            if let found {
                files?[at] = found
            } else {
                files?.remove(at: at)
                model.notice = "\(path) has no changes any more"
            }
        }
    }

    private func write() {
        writing = true
        Task {
            defer { writing = false }
            if case let .text(text)? = await model.ask(.git(.draft(thread: place))) { message = text }
        }
    }

    private func ship(_ reach: Reach) {
        busy = true
        let place = place
        repo = model.git?.at
        Task {
            defer { busy = false }
            if model.git?.files.isEmpty == false {
                guard await model.ship(.git(.commit(thread: place, message: message))) else { return }
            }
            if reach != .commit {
                guard await model.ship(.git(.push(thread: place))) else { return }
            }
            if reach == .pullRequest {
                let parts = message.split(separator: "\n", maxSplits: 1).map(String.init)
                let command = Command.git(.pullRequest(thread: place, title: parts.first ?? "", body: parts.dropFirst().first ?? ""))
                guard await model.ship(command) else { return }
            }
            await load()
        }
    }
}
