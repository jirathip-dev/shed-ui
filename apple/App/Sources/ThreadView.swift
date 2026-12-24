import ShedFFI
import SwiftUI

struct ThreadView: View {
    let id: String
    let gone: () -> Void
    @Environment(Model.self) private var model
    @State private var panel: Panel?
    @State private var renaming: Thread?
    @State private var deleting: Thread?
    @State private var attachments = Attachments()
    @State private var browser = Browser()
    @State private var reader = Reader()
    @State private var side: Side?

    enum Panel: Hashable, Identifiable {
        case changes, files, terminal, browser
        case pull(String)
        var id: Self { self }
    }

    var body: some View {
        content
            .background(Tone.bg)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) { heading }
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button("Terminal", systemImage: "terminal") { panel = .terminal }
                    more
                }
            }
            .task(id: model.link == .online) {
                if model.link == .online { await model.open(id) }
            }
            .onChange(of: conversation?.thread.unread) {
                if conversation?.thread.unread == true { model.tell(.thread(.seen(thread: id))) }
            }
            .onChange(of: conversation?.thread.status) { Task { await model.refreshGit() } }
            .onChange(of: model.snapshot?.threads.contains { $0.id == id }) { _, there in
                if there == false { gone() }
            }
            .onDisappear { if model.current == id, panel == nil { model.leave() } }
            .environment(reader)
            .onDisappear { if panel == nil { reader.stop() } }
            .modifier(ThreadDialogs(renaming: $renaming, deleting: $deleting))
            .sheet(item: $side) { SideForm(side: $0) }
            .sheet(item: $panel) { panel in
                Group {
                    switch panel {
                    case .changes: ChangesView(thread: id)
                    case .files: FilesView(thread: id)
                    case .terminal: TerminalView(thread: id)
                    case .browser: BrowserView(thread: id, browser: browser, attachments: attachments)
                    case let .pull(place): PullSheet(place: place) { self.panel = nil }
                    }
                }
                .presentationSizing(.page)
                .modifier(SheetTrouble())
            }
    }

    private var conversation: Conversation? {
        model.conversation?.thread.id == id ? model.conversation : nil
    }

    private var more: some View {
        Menu("More", systemImage: "ellipsis") {
            Button("Changes", systemImage: "plus.forwardslash.minus") { panel = .changes }
            Button("Files", systemImage: "folder") { panel = .files }
            Button("Browser", systemImage: "globe") { panel = .browser }
            Button("New side chat", systemImage: "bubble.left") { side = Side(thread: id) }
            Menu("Session", systemImage: "arrow.triangle.branch") {
                Button("Fork this thread") { Task { await model.fork(id, at: nil) } }
                Button("Start a new session") { model.tell(.thread(.clear(thread: id))) }
                Button("Restart the agent") { model.tell(.thread(.restart(thread: id))) }
            }
            if let thread = conversation?.thread {
                if let place = pullPlace(thread) {
                    Button("Pull request", systemImage: "arrow.triangle.pull") { panel = .pull(place) }
                }
                if let link = safeLink(thread.pullRequest) {
                    SwiftUI.Link(destination: link) { Label("Open on the web", systemImage: "arrow.up.right") }
                }
                Divider()
                ThreadMenu(thread: thread, rename: { renaming = thread }, delete: { deleting = thread })
            }
        }
    }

    private func pullPlace(_ thread: Thread) -> String? {
        guard let project = thread.project, let number = thread.pullRequest?.split(separator: "/").last else { return nil }
        return "pull/\(project)/\(number)"
    }

    private var heading: some View {
        VStack(spacing: 1) {
            Text(conversation?.thread.title ?? "").font(.subheadline.weight(.semibold)).lineLimit(1)
            if let thread = conversation?.thread {
                Text([model.project(of: thread), thread.branch].compactMap(\.self).joined(separator: " · "))
                    .font(.caption2)
                    .foregroundStyle(Tone.muted)
                    .lineLimit(1)
            }
        }
    }

    @ViewBuilder private var content: some View {
        if let conversation {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    ForEach(conversation.rows, id: \.key) { row in
                        RowView(row: row, cwd: conversation.thread.cwd) { model.toggle($0) }.equatable()
                    }
                }
                .padding(16)
                .frame(maxWidth: 752)
                .frame(maxWidth: .infinity)
            }
            .defaultScrollAnchor(.bottom)
            .defaultScrollAnchor(.bottom, for: .sizeChanges)
            .scrollDismissesKeyboard(.interactively)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 8) {
                    if model.link != .online { LinkRow().font(.footnote) }
                    working(conversation.thread)
                    if let why = conversation.thread.error { FailureCard(text: why) }
                    QueueView(conversation: conversation, attachments: attachments)
                    if let approval = conversation.approval { ApprovalCard(thread: id, approval: approval) }
                    if let git = model.git, git.repo { gitRow(git, conversation.thread) }
                    pullRow(conversation.thread)
                    SideChats(thread: conversation.thread)
                    if reader.item != nil { ReaderBar(reader: reader) }
                    ComposerView(conversation: conversation, attachments: attachments) { side = Side(thread: id, text: $0) }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
                .frame(maxWidth: 776)
                .frame(maxWidth: .infinity)
                .background(Tone.bg.opacity(0.94))
            }
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder private func working(_ thread: Thread) -> some View {
        if thread.status == .working || thread.status == .starting {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                if thread.status == .starting {
                    Text("Starting the agent")
                } else {
                    TimelineView(.periodic(from: .now, by: 1)) { _ in
                        Text("Working for \(Elapsed.since(thread.workingSince))").monospacedDigit()
                    }
                }
                Spacer()
            }
            .font(.caption)
            .foregroundStyle(Tone.muted)
            .padding(.horizontal, 4)
        }
    }

    @ViewBuilder private func pullRow(_ thread: Thread) -> some View {
        if let place = pullPlace(thread), let number = place.split(separator: "/").last {
            Button { panel = .pull(place) } label: {
                HStack(spacing: 8) {
                    Image(systemName: "arrow.triangle.pull").foregroundStyle(pullColor(thread.pullState ?? "open"))
                    Text("Pull request #\(number)")
                    Spacer()
                    Text(thread.pullState?.lowercased() ?? "open")
                    Image(systemName: "chevron.right").imageScale(.small)
                }
                .font(.caption)
                .foregroundStyle(Tone.muted)
                .padding(.horizontal, 4)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
    }

    @ViewBuilder private func gitRow(_ git: Git, _ thread: Thread) -> some View {
        if unfinished(git: git, pullRequest: thread.pullRequest != nil) {
            Button { panel = .changes } label: {
                HStack(spacing: 8) {
                    Image(systemName: "plus.forwardslash.minus")
                    Text(git.files.isEmpty ? "Push & PR" : git.files.count == 1 ? "1 changed file" : "\(git.files.count) changed files")
                    Spacer()
                    if !git.files.isEmpty {
                        Text("+\(git.additions)").foregroundStyle(Tone.ok)
                        Text("-\(git.deletions)").foregroundStyle(Tone.bad)
                    }
                    Image(systemName: "chevron.right").imageScale(.small)
                }
                .font(.caption)
                .foregroundStyle(Tone.muted)
                .padding(.horizontal, 4)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
    }
}

struct PullSheet: View {
    let place: String
    let close: () -> Void
    @Environment(Model.self) private var model

    var body: some View {
        PageStack(place: place) {
            close()
            model.wanted = $0
        }
        .safeAreaInset(edge: .bottom) { Button("Close", role: .close, action: close).padding(8) }
    }
}

struct FailureCard: View {
    let text: String

    var body: some View {
        Label(text, systemImage: "exclamationmark.triangle")
            .font(.footnote)
            .foregroundStyle(Tone.bad)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            .background(Tone.removed, in: .rect(cornerRadius: 12))
    }
}

struct ApprovalCard: View {
    let thread: String
    let approval: Approval
    @Environment(Model.self) private var model
    @State private var sent = false
    @State private var asking: Asked?

    var body: some View {
        let answers = approvalAnswers(approval: approval)
        let layout = answers.long ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        VStack(alignment: .leading, spacing: 10) {
            Label(answers.heading, systemImage: "lock").font(.subheadline.weight(.semibold))
            if !approval.detail.isEmpty {
                ScrollView {
                    Text(approval.detail)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                }
                .frame(maxHeight: 150)
                .fixedSize(horizontal: false, vertical: true)
                .background(Tone.code, in: .rect(cornerRadius: 8))
            }
            layout {
                ForEach(answers.options, id: \.id) { option in
                    let color = option.kind.hasPrefix("reject") ? Tone.bad : option.kind == "allow_once" ? Tone.primary : Tone.fg
                    Button { answer(option.id) } label: {
                        Text(option.name).font(.subheadline.weight(.medium)).lineLimit(1).minimumScaleFactor(0.7).frame(maxWidth: .infinity)
                    }
                    .modifier(Prominent(on: option.kind == "allow_once"))
                    .tint(color)
                }
            }
            .disabled(sent)
        }
        .padding(14)
        .background(Tone.card, in: .rect(cornerRadius: 16))
        .overlay { RoundedRectangle(cornerRadius: 16).stroke(Tone.warn.opacity(0.45)) }
        .onChange(of: approval.id) { (sent, asking) = (false, nil) }
        .sheet(item: $asking) { form in AskView(asked: form) { model.notice = $0.text } }
    }

    private func answer(_ choice: String) {
        sent = true
        Task {
            let reply = await model.ask(.thread(.answer(thread: thread, approval: approval.id, choice: choice)))
            if case let .outcome(outcome)? = reply, let form = outcome.ask {
                asking = Asked(action: form, note: outcome.text)
            }
            sent = reply != nil && asking == nil
        }
    }
}

struct Prominent: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.buttonStyle(.borderedProminent) } else { content.buttonStyle(.bordered) }
    }
}
