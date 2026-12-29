import ShedFFI
import SwiftUI

struct ThreadView: View {
    let id: String
    let gone: () -> Void
    @Environment(Model.self) private var model
    @State private var panel: Panel?
    @State private var renaming: Thread?
    @State private var deleting: Thread?
    @State private var grouping: [Thread]?
    @State private var napping: Thread?
    @State private var using: Thread?
    @State private var asking: Asked?
    @State private var browser = Browser()
    @State private var reader = Reader()
    @State private var side: Side?
    @State private var linking = false
    @State private var asked: Asked?

    private var attachments: Attachments { model.attachments(of: id) }

    enum Panel: Hashable, Identifiable {
        case changes, files, terminal, browser, glass, team
        case pull(String)
        case file(Aimed)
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
                let opened = await model.open(id)
                let gone = model.snapshot.map { shown in !shown.threads.contains { $0.id == id } } ?? false
                if gone, !opened, model.link == .online, !Task.isCancelled { self.gone() }
            }
            .onChange(of: conversation?.thread.unread) {
                if conversation?.thread.unread == true { model.tell(.thread(.seen(thread: id))) }
            }
            .onChange(of: conversation?.thread.status) { Task { await model.refreshGit() } }
            .onChange(of: model.snapshot?.threads.contains { $0.id == id }) { _, there in
                if there == false { gone() }
            }
            .onDisappear { if model.current == id, panel == nil { model.leave() } }
            .onChange(of: model.aimed) { _, aimed in
                guard let aimed else { return }
                (model.aimed, panel) = (nil, .file(aimed))
            }
            .environment(reader)
            .onDisappear { if panel == nil { reader.stop() } }
            .modifier(ThreadDialogs(renaming: $renaming, deleting: $deleting, grouping: $grouping, napping: $napping, using: $using, asking: $asking))
            .modifier(LinkDialog(thread: id, shown: $linking))
            .sheet(item: $asked) { AskView(asked: $0) { _ in Task { await model.refreshGit() } } }
            .sheet(item: $side) { SideForm(side: $0) }
            .sheet(item: $panel) { panel in
                Group {
                    switch panel {
                    case .changes: ChangesView(thread: id)
                    case .files: FilesView(thread: id)
                    case .terminal: TerminalView(thread: id)
                    case .browser: BrowserView(thread: id, browser: browser, attachments: attachments)
                    case .glass: GlassView(thread: id) { self.panel = .pull($0) }
                    case .team: TeamView(thread: id) { self.panel = .pull($0) }
                    case let .file(aimed): FilesView(thread: id, aimed: aimed)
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
            if model.git?.repo != false {
                Button("Changes", systemImage: "plus.forwardslash.minus") { panel = .changes }
            }
            Button("Files", systemImage: "folder") { panel = .files }
            Button("Browser", systemImage: "globe") { panel = .browser }
            if conversation?.thread.glass != nil {
                Button("Live screen", systemImage: "eye") { panel = .glass }
            }
            Button("Agents", systemImage: "person.2") { panel = .team }
            Button("Simulators and phones", systemImage: "iphone") { panel = .pull("phones/\(id)") }
            Button("New side chat", systemImage: "bubble.left") { side = Side(thread: id) }
            Menu("Session", systemImage: "arrow.triangle.branch") {
                Button("Start a new session") { model.tell(.thread(.clear(thread: id))) }
                Button("Restart the agent") { model.tell(.thread(.restart(thread: id))) }
            }
            if let thread = conversation?.thread {
                if let place = pullPlace(thread: thread, git: model.git) {
                    Button("Pull request", systemImage: "arrow.triangle.pull") { panel = .pull(place) }
                }
                if let link = safeLink(thread.pullRequest) {
                    SwiftUI.Link(destination: link) { Label("Open on the web", systemImage: "arrow.up.right") }
                }
                LinkedMenu(thread: thread) { linking = true }
                if let git = model.git, git.repo, git.remote == nil, git.at == nil, let project = thread.project {
                    Button("Publish repository", systemImage: "arrow.up.circle") { publish(project) }
                }
                Divider()
                ThreadMenu(thread: thread, rename: { renaming = thread }, delete: { deleting = thread }, group: { grouping = [thread] }, nap: { napping = thread }, use: { using = thread }, open: { panel = .pull($0) }, ask: { asking = Asked(action: $0) })
            }
        }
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
            ScrollViewReader { place in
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
                .modifier(GoAlong(reader: reader, place: place))
                .task(id: Search(goal: model.goal, all: conversation.live)) { await go(to: model.goal, in: place) }
            }
            .defaultScrollAnchor(.bottom)
            .defaultScrollAnchor(.bottom, for: .sizeChanges)
            .scrollDismissesKeyboard(.interactively)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 8) {
                    if model.link != .online { LinkRow().font(.footnote) }
                    working(conversation.thread)
                    if let why = conversation.thread.error { FailureCard(text: why) }
                    if let limit = conversation.thread.limit { LimitCard(thread: conversation.thread, limit: limit) }
                    ForEach(model.waiting.filter { $0.thread == id && $0.text != nil }, id: \.id) { LetterRow(letter: $0) }
                    QueueView(conversation: conversation, attachments: attachments)
                    if let approval = conversation.approval { ApprovalCard(thread: id, approval: approval) { panel = .pull($0) } }
                    if let git = model.git, git.repo { gitRow(git, conversation.thread) }
                    pullRow(conversation.thread)
                    TeamRow(team: model.team(of: id)) { panel = .team }
                    SideChats(thread: conversation.thread)
                    if let name = conversation.thread.glass { GlassCard(name: name) { panel = .glass } }
                    if reader.item != nil { ReaderBar(reader: reader) }
                    if let moved = conversation.thread.moved {
                        MovedCard(moved: moved) { panel = .pull(moved.place) } more: { panel = .pull("move/\(id)") }
                    } else {
                        ComposerView(conversation: conversation, attachments: attachments) { side = Side(thread: id, text: $0) }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
                .frame(maxWidth: 776)
                .frame(maxWidth: .infinity)
                .background(Tone.bg.opacity(0.94))
            }
        } else if model.link == .offline {
            ContentUnavailableView("This thread is not kept on this device", systemImage: "wifi.slash")
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private struct Search: Equatable {
        let goal: Goal?
        let all: Bool
    }

    private func go(to goal: Goal?, in place: ScrollViewProxy) async {
        guard let goal, goal.thread == id else { return }
        let all = conversation?.live == true
        let key = await model.find(goal)
        guard !Task.isCancelled else { return }
        if let key {
            guard (try? await Task.sleep(for: .milliseconds(200))) != nil else { return }
            withAnimation { place.scrollTo(key, anchor: .top) }
        }
        if key != nil || all, model.goal == goal { model.goal = nil }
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
        if let place = pullPlace(thread: thread, git: model.git), let number = place.split(separator: "/").last {
            HStack(spacing: 8) {
                pullButton(thread, place, String(number))
                if thread.pullState ?? "open" == "open", thread.parent == nil { watchButton(thread) }
            }
        }
    }

    private func watchButton(_ thread: Thread) -> some View {
        Button(thread.watched ? "Stop watching" : "Watch", systemImage: thread.watched ? "eye.fill" : "eye") {
            model.tell(.git(.watch(thread: thread.id, on: !thread.watched)))
        }
        .labelStyle(Reachable())
        .padding(-10)
        .foregroundStyle(thread.watched ? Tone.primary : Tone.muted)
        .accessibilityHint("The agent hears of checks, comments and conflicts")
    }

    private func pullButton(_ thread: Thread, _ place: String, _ number: String) -> some View {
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

    private func publish(_ project: String) {
        Task {
            guard case let .page(page)? = await model.ask(.page(.show(place: "project/\(project)"))) else { return }
            asked = page.actions.first { $0.act == "project.publish" }.map { Asked(action: $0) }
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
                        Text("+\(git.additions)").foregroundStyle(Tone.plus)
                        Text("-\(git.deletions)").foregroundStyle(Tone.minus)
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
    let look: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.openURL) private var openURL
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
        .modifier(Raised(edge: Tone.need.opacity(0.45)))
        .onChange(of: approval.id) { (sent, asking) = (false, nil) }
        .sheet(item: $asking) { form in
            AskView(asked: form) { outcome in
                if let link = safeLink(outcome.link) { openURL(link) }
                if let next = outcome.ask {
                    asking = Asked(action: next, note: outcome.text)
                } else {
                    model.notice = outcome.text
                }
            }
        }
    }

    private func answer(_ choice: String) {
        sent = true
        Task {
            let reply = await model.ask(.thread(.answer(thread: thread, approval: approval.id, choice: choice)))
            var stays = reply == nil
            if case let .outcome(outcome)? = reply {
                if let form = outcome.ask { asking = Asked(action: form, note: outcome.text) }
                if let place = outcome.place { look(place) }
                stays = asking != nil || outcome.place != nil
            }
            sent = !stays
        }
    }
}

struct Prominent: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.buttonStyle(Solid()) } else { content.buttonStyle(.bordered) }
    }
}
