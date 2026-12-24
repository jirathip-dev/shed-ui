import ShedFFI
import SwiftUI

struct FilesView: View {
    let thread: String
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var found: [Entry] = []

    var body: some View {
        NavigationStack {
            Group {
                if query.isEmpty {
                    FolderView(thread: thread, path: "", title: "Files")
                } else {
                    List(found, id: \.path) { entry in
                        NavigationLink(value: entry) { Label(entry.path, systemImage: "doc.text").lineLimit(1).truncationMode(.head) }
                    }
                    .overlay { if found.isEmpty { ContentUnavailableView.search(text: query) } }
                    .navigationTitle("Files")
                    .navigationBarTitleDisplayMode(.inline)
                }
            }
            .navigationDestination(for: Entry.self) { entry in
                if entry.folder {
                    FolderView(thread: thread, path: entry.path, title: entry.name)
                } else {
                    FileView(thread: thread, entry: entry)
                }
            }
            .searchable(text: $query, prompt: "Find a file")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
        }
        .task(id: query) { await search() }
    }

    private func search() async {
        guard !query.isEmpty else {
            found = []
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        if case let .names(names)? = try? await model.attempt(.files(.find(thread: thread, query: query))), !Task.isCancelled {
            found = names.map { Entry(name: uploadName(upload: $0), path: $0, folder: false) }
        }
    }
}

struct FolderView: View {
    let thread: String
    let path: String
    let title: String
    @Environment(Model.self) private var model
    @State private var entries: [Entry]?

    var body: some View {
        List(entries ?? [], id: \.path) { entry in
            NavigationLink(value: entry) {
                Label(entry.name, systemImage: entry.folder ? "folder" : isPicture(name: entry.name) ? "photo" : "doc.text")
            }
        }
        .overlay { if entries == nil { ProgressView() } }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            if case let .entries(read)? = await model.ask(.files(.list(thread: thread, path: path))) {
                entries = read
            } else {
                entries = []
            }
        }
    }
}

struct FileView: View {
    let thread: String
    let entry: Entry
    @Environment(Model.self) private var model
    @State private var text: String?
    @State private var lines: [AttributedString] = []
    @State private var picture: UIImage?
    @State private var draft: String?
    @State private var plain = false
    @State private var loading = true
    @State private var discarding = false
    @FocusState private var typing: Bool

    private var prose: Bool { isProse(name: entry.name) }

    var body: some View {
        content
            .background(Tone.bg)
            .overlay { if loading { ProgressView() } }
            .navigationTitle(entry.name)
            .navigationBarTitleDisplayMode(.inline)
            .navigationBarBackButtonHidden(draft != nil)
            .toolbar { tools }
            .confirmationDialog("Discard your changes?", isPresented: $discarding, titleVisibility: .visible) {
                Button("Discard", role: .destructive) { draft = nil }
            }
            .task { await load() }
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
        } else if let text, prose, !plain {
            ScrollView { MessageView(text: text).padding(16) }
        } else {
            code
        }
    }

    private var code: some View {
        ScrollView([.vertical, .horizontal]) {
            LazyVStack(alignment: .leading, spacing: 2) {
                ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                    HStack(alignment: .top, spacing: 10) {
                        Text("\(index + 1)").foregroundStyle(Tone.faint).frame(width: 38, alignment: .trailing)
                        Text(line)
                    }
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
        if let draft {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel", role: .cancel) { if draft == text { self.draft = nil } else { discarding = true } }
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Save") { Task { await save(draft) } }.disabled(draft == text).keyboardShortcut("s")
            }
        } else if let text {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if prose {
                    Button(plain ? "Preview" : "Source", systemImage: plain ? "eye" : "chevron.left.forwardslash.chevron.right") {
                        plain.toggle()
                    }
                }
                Button("Edit", systemImage: "pencil") { self.draft = text }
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
        } else if case let .text(read)? = await model.ask(.files(.read(thread: thread, path: entry.path))) {
            show(read)
        }
    }

    private func show(_ read: String) {
        (text, lines) = (read, codeLines(name: entry.name, code: read).map(coloured))
    }

    private func save(_ draft: String) async {
        guard let text, await model.ask(.files(.save(thread: thread, path: entry.path, was: text, text: draft))) != nil else { return }
        show(draft)
        self.draft = nil
        await model.refreshGit()
    }
}
