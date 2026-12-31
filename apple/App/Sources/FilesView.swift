import ShedFFI
import SwiftUI

struct FilesView: View {
    let thread: String
    var aimed: Aimed?
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var path: [Entry] = []
    @State private var query = ""
    @State private var found: [Entry] = []

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if query.isEmpty {
                    FolderView(thread: thread, path: "", title: "Files")
                } else {
                    List(found, id: \.path) { entry in
                        NavigationLink(value: entry) { Label(entry.path, systemImage: "doc.text").lineLimit(1).truncationMode(.head) }
                    }
                    .overlay { if found.isEmpty { ContentUnavailableView.search(text: query) } }
                    .modifier(Fading())
                    .navigationTitle("Files")
                    .navigationBarTitleDisplayMode(.inline)
                }
            }
            .navigationDestination(for: Entry.self) { entry in
                if entry.folder || isPack(name: entry.path) {
                    FolderView(thread: thread, path: entry.path, title: entry.name)
                } else {
                    FileView(thread: thread, entry: entry, line: entry.path == path.first?.path ? aimed?.line : nil)
                }
            }
            .searchable(text: $query, prompt: "Find a file")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
        }
        .task(id: query) { await search() }
        .task { await show() }
    }

    private func show() async {
        guard let aimed, path.isEmpty else { return }
        let folder = model.conversation.map { $0.thread.cwd + "/" } ?? ""
        let wanted = aimed.path.hasPrefix(folder) ? String(aimed.path.dropFirst(folder.count)) : aimed.path
        var names: [String] = []
        if case let .names(all)? = try? await model.attempt(.files(.find(thread: thread, query: wanted))) { names = all }
        let ends = names.filter { $0.hasSuffix("/" + wanted) }
        let real = !names.contains(wanted) && ends.count == 1 ? ends[0] : wanted
        path = [Entry(name: uploadName(upload: real), path: real, folder: false)]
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
                Label(entry.name, systemImage: entry.folder ? "folder" : isPack(name: entry.name) ? "archivebox" : isPicture(name: entry.name) ? "photo" : "doc.text")
            }
        }
        .overlay { if entries == nil { ProgressView() } }
        .modifier(Fading())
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
