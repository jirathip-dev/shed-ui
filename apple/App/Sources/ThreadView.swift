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
    @State private var space = Space()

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
                    TeamButton(team: model.team(of: id), left: model.leftAtWork(id)) { panel = .team }
                    if hasGit, let thread = conversation?.thread {
                        GitMenu(thread: thread, git: model.git) { panel = .changes } open: { panel = .pull($0) } publish: { publish($0) }
                    }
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
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { space.all = $0 }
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

    private var hasGit: Bool { model.git?.repo ?? (conversation?.thread.branch != nil) }

    private var more: some View {
        Menu("More", systemImage: "ellipsis") {
            Button("Terminal", systemImage: "terminal") { panel = .terminal }
            Button("Files", systemImage: "folder") { panel = .files }
            Button("Browser", systemImage: "globe") { panel = .browser }
            if conversation?.thread.glass != nil {
                Button("Live screen", systemImage: "eye") { panel = .glass }
            }
            Button("Simulators and phones", systemImage: "iphone") { panel = .pull("phones/\(id)") }
            Button("New side chat", systemImage: "bubble.left") { side = Side(thread: id) }
            Menu("Session", systemImage: "arrow.triangle.branch") {
                Button("Start a new session") { model.tell(.thread(.clear(thread: id))) }
                Button("Restart the agent") { model.tell(.thread(.restart(thread: id))) }
            }
            if let thread = conversation?.thread {
                if !hasGit { PullItems(thread: thread, git: nil) { panel = .pull($0) } }
                LinkedMenu(thread: thread) { linking = true }
                Divider()
                ThreadMenu(thread: thread, inside: true, rename: { renaming = thread }, delete: { deleting = thread }, group: { grouping = [thread] }, nap: { napping = thread }, use: { using = thread }, open: { panel = .pull($0) }, ask: { asking = Asked(action: $0) })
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
            TalkView(conversation: conversation, reader: reader)
            .modifier(Fading(edges: [.top, .bottom]))
            .modifier(Veil())
            .safeAreaBar(edge: .bottom, spacing: 0) {
                GlassEffectContainer(spacing: 0) {
                    VStack(spacing: 8) {
                        if let why = conversation.thread.error { FailureCard(text: why) }
                        if let limit = conversation.thread.limit { LimitCard(thread: conversation.thread, limit: limit) }
                        ForEach(model.waiting.filter { $0.thread == id && $0.text != nil }, id: \.id) { LetterRow(letter: $0) }
                        QueueView(conversation: conversation, attachments: attachments)
                        if let approval = conversation.approval { WaitingCard(thread: id, approval: approval, space: space) { panel = .pull($0) } }
                        SlimRows {
                            LinkRow()
                            TeamRow(team: model.team(of: id), left: model.leftAtWork(id)) { panel = .team } keep: { model.letWork(id) }
                            SideChats(thread: conversation.thread)
                        }
                        if let name = conversation.thread.glass { GlassCard(name: name) { panel = .glass } }
                        if reader.item != nil { ReaderBar(reader: reader) }
                        if let moved = conversation.thread.moved {
                            MovedCard(moved: moved) { panel = .pull(moved.place) } more: { panel = .pull("move/\(id)") }
                        } else {
                            ComposerView(conversation: conversation, attachments: attachments) { side = Side(thread: id, text: $0) }
                        }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
                .frame(maxWidth: 776)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { space.taken = $0 }
                .frame(maxWidth: .infinity)
            }
        } else if model.link == .offline {
            ContentUnavailableView("This thread is not kept on this device", systemImage: "wifi.slash")
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func publish(_ project: String) {
        Task {
            guard case let .page(page)? = await model.ask(.page(.show(place: "project/\(project)"))) else { return }
            asked = page.actions.first { $0.act == "project.publish" }.map { Asked(action: $0) }
        }
    }
}

/// The lines above the message box, together on one pane like it.
struct SlimRows<Rows: View>: View {
    @ViewBuilder let rows: Rows

    var body: some View {
        Group(subviews: rows) { all in
            if !all.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(all) { $0.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 5) }
                }
                .font(.caption)
                .padding(.horizontal, 14)
                .padding(.vertical, 4)
                .modifier(Pane())
            }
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
            .modifier(Pane(hue: Tone.bad))
    }
}

struct ApprovalCard: View {
    let thread: String
    let approval: Approval
    let hide: () -> Void
    let look: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.openURL) private var openURL
    @State private var sent = false
    @State private var asking: Asked?
    @State private var refusing: String?

    var body: some View {
        let words = cardText()
        let answers = approvalAnswers(approval: approval)
        let layout = answers.long ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top) {
                Label(answers.heading, systemImage: "lock").font(.subheadline.weight(.semibold)).frame(minHeight: 36)
                Spacer(minLength: 0)
                Button(words.hideRequest, systemImage: "chevron.down", action: hide).labelStyle(Reachable()).tint(Tone.fg).disabled(sent)
            }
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
                    let main = option.kind == "allow_once"
                    Button { if approvalRefuses(approval: approval, choice: option.id) { refusing = option.id } else { answer(option.id) } } label: {
                        Text(option.name).font(.subheadline.weight(.medium)).lineLimit(1).minimumScaleFactor(0.7).frame(maxWidth: .infinity)
                            .foregroundStyle(main ? Tone.onPrimary : Tone.fg)
                    }
                    .modifier(Prominent(on: main))
                    .tint(option.kind.hasPrefix("reject") ? Tone.bad : main ? Tone.primary : Tone.fg)
                }
            }
            .disabled(sent)
        }
        .padding(14)
        .modifier(Pane(hue: Tone.need))
        .onChange(of: Reply.key(thread, approval)) { (sent, asking, refusing) = (false, nil, nil) }
        .alert(words.sure, isPresented: Binding { refusing != nil } set: { if !$0 { refusing = nil } }, presenting: refusing) { choice in
            Button(words.refuse, role: .destructive) { answer(choice) }
            Button(words.back, role: .cancel) {}
        }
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
            let reply = await model.ask(.thread(.answer(thread: thread, approval: approval.id, asking: approval.asking, choice: choice)))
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
