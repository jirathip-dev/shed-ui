import ShedFFI
import SwiftUI

struct FileView: View {
    let thread: String
    let entry: Entry
    var line: UInt32?
    @Environment(Model.self) private var model
    @State private var text: String?
    @State private var lines: [AttributedString] = []
    @State private var picture: UIImage?
    @State private var draft: String?
    @State private var plain = false
    @State private var loading = true
    @State private var look: URL?
    @State private var theirs: String?
    @State private var saving = false
    @FocusState private var typing: Bool

    private var prose: Bool { isProse(name: entry.name) }

    var body: some View {
        content
            .background(Tone.bg)
            .overlay { if loading { ProgressView() } }
            .navigationTitle(entry.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { tools }
            .alert("This file changed while you were editing it", isPresented: Binding { theirs != nil } set: { _ in }) {
                Button("Keep mine") { settle(mine: true) }
                Button("Keep the other text", role: .destructive) { settle(mine: false) }
            } message: {
                Text("Which text should stay?")
            }
            .task { await load() }
            .task(id: draft) {
                try? await Task.sleep(for: .milliseconds(800))
                if !Task.isCancelled { Task { await save() } }
            }
            .onDisappear {
                forget(look)
                Task { await save() }
            }
    }

    @ViewBuilder private var content: some View {
        if let picture {
            ZoomView(picture: picture)
        } else if draft != nil {
            TextEditor(text: Binding { draft ?? "" } set: { self.draft = $0 })
                .focused($typing)
                .onAppear { typing = true }
                .font(.footnote.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .scrollContentBackground(.hidden)
                .padding(.horizontal, 8)
        } else if let look, !plain, line == nil {
            LookView(file: look).ignoresSafeArea(edges: .bottom)
        } else if let text, prose, !plain, line == nil {
            ScrollView { MessageView(text: text).padding(16) }
        } else {
            code
        }
    }

    private var code: some View {
        ScrollViewReader { reader in
            listing.onChange(of: lines.count) {
                if let line { reader.scrollTo(Int(line) - 1, anchor: .leading) }
            }
        }
    }

    private var listing: some View {
        ScrollView([.vertical, .horizontal]) {
            LazyVStack(alignment: .leading, spacing: 2) {
                ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                    HStack(alignment: .top, spacing: 10) {
                        Text("\(index + 1)").foregroundStyle(Tone.faint).frame(width: 38, alignment: .trailing)
                        Text(line)
                    }
                    .background(self.line.map { Int($0) - 1 } == index ? Tone.message : .clear)
                }
            }
            .modifier(CodeWidth(longest: lines.map(\.characters.count).max() ?? 0))
            .font(.caption.monospaced())
            .padding(.vertical, 12)
            .padding(.trailing, 16)
        }
        .defaultScrollAnchor(.topLeading)
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        if draft != nil {
            ToolbarItem(placement: .status) {
                Text(draft == text ? "Saved" : "Saving").font(.caption).foregroundStyle(Tone.faint)
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Done") { Task { await finish() } }.disabled(saving).keyboardShortcut("s")
            }
        } else if let text {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if prose || look != nil, line == nil {
                    Button(plain ? "Preview" : "Source", systemImage: plain ? "eye" : "chevron.left.forwardslash.chevron.right") {
                        plain.toggle()
                    }
                }
                if !entry.path.hasPrefix("/"), !entry.path.contains("!/") {
                    Button("Edit", systemImage: "pencil") { self.draft = text }
                }
                Menu("More", systemImage: "ellipsis") {
                    Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
                    Button("Copy path", systemImage: "link") { UIPasteboard.general.string = entry.path }
                }
            }
        }
    }

    private func load() async {
        defer { loading = false }
        if isPicture(name: entry.name), !entry.name.lowercased().hasSuffix(".svg") {
            picture = await model.file(thread: thread, path: entry.path).flatMap(UIImage.init(data:))
        } else if !isText(name: entry.name) {
            look = await model.file(thread: thread, path: entry.path).flatMap { shelved(entry.name, $0) }
        } else if case let .text(read)? = await model.ask(.files(.read(thread: thread, path: entry.path))) {
            show(read)
        }
    }

    private func show(_ read: String) {
        (text, lines) = (read, codeLines(name: entry.name, code: read).map(coloured))
        guard isDrawn(name: entry.name) else { return }
        forget(look)
        look = shelved(entry.name, Data(read.utf8))
    }

    private func finish() async {
        guard await save() else { return }
        if let draft { show(draft) }
        draft = nil
    }

    @discardableResult private func save() async -> Bool {
        guard let mine = draft, let was = text, !saving, theirs == nil else { return false }
        if mine == was { return true }
        saving = true
        defer { saving = false }
        let place = FilesCall.save(thread: thread, path: entry.path, was: was, text: mine)
        do {
            _ = try await model.attempt(.files(place))
        } catch {
            if case let .text(now)? = try? await model.attempt(.files(.read(thread: thread, path: entry.path))), now != was {
                theirs = now
            } else {
                model.trouble = model.message(error)
            }
            return false
        }
        text = mine
        await model.refreshGit()
        return draft == mine
    }

    private func settle(mine: Bool) {
        guard let other = theirs else { return }
        (text, theirs) = (other, nil)
        if !mine { draft = other }
        Task { await save() }
    }
}
