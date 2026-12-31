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
    @State private var plain = false
    @State private var loading = true
    @State private var look: URL?
    @State private var edit: Edit?
    @FocusState private var typing: Bool

    private var prose: Bool { isProse(name: entry.name) }

    var body: some View {
        content
            .background(Tone.bg)
            .overlay { if loading { ProgressView() } }
            .navigationTitle(entry.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { tools }
            .alert("This file changed while you were editing it", isPresented: Binding { edit?.theirs != nil } set: { _ in }) {
                Button("Keep mine") { settle(mine: true) }
                Button("Keep the other text", role: .destructive) { settle(mine: false) }
            } message: {
                Text("Which text should stay?")
            }
            .task { await load() }
            .task(id: edit?.mine) {
                try? await Task.sleep(for: .milliseconds(800))
                if !Task.isCancelled { save() }
            }
            .onDisappear {
                forget(look)
                save()
            }
    }

    @ViewBuilder private var content: some View {
        if let picture {
            ZoomView(picture: picture)
        } else if let edit {
            TextEditor(text: Binding { edit.mine } set: { edit.mine = $0 })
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
            ScrollView { MessageView(text: text).padding(16) }.modifier(Fading())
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
        .modifier(Fading())
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        if let edit {
            ToolbarItem(placement: .status) {
                Text(edit.saved ? "Saved" : "Saving").font(.caption).foregroundStyle(Tone.faint)
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Done") { Task { await finish(edit) } }.disabled(edit.saving).keyboardShortcut("s")
            }
        } else if let text {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if prose || look != nil, line == nil {
                    Button(plain ? "Preview" : "Source", systemImage: plain ? "eye" : "chevron.left.forwardslash.chevron.right") {
                        plain.toggle()
                    }
                }
                if !entry.path.hasPrefix("/"), !entry.path.contains("!/") {
                    Button("Edit", systemImage: "pencil") { edit = model.edit(thread: thread, path: entry.path, text: text) }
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
            edit = model.unsaved(thread: thread, path: entry.path)
        }
    }

    private func show(_ read: String) {
        (text, lines) = (read, codeLines(name: entry.name, code: read).map(coloured))
        guard isDrawn(name: entry.name) else { return }
        forget(look)
        look = shelved(entry.name, Data(read.utf8))
    }

    private func finish(_ edit: Edit) async {
        await model.save(edit, thread: thread, path: entry.path)
        guard edit.saved else { return }
        show(edit.mine)
        self.edit = nil
    }

    private func save() {
        guard let edit else { return }
        Task { await model.save(edit, thread: thread, path: entry.path) }
    }

    private func settle(mine: Bool) {
        edit?.settle(mine: mine)
        save()
    }
}
