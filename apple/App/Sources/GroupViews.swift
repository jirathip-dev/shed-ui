import ShedFFI
import SwiftUI

struct GroupedRows<Row: View>: View {
    let threads: [Thread]
    var grouped = true
    @ViewBuilder let row: (Thread) -> Row
    @AppStorage("shutGroups") private var shut = ""

    private var closed: Set<String> { Set(shut.split(separator: "\n").map(String.init)) }

    var body: some View {
        ForEach(Array((grouped ? threadRuns(threads: threads) : [Run(group: nil, threads: threads)]).enumerated()), id: \.offset) { _, run in
            if let group = run.group {
                let open = !closed.contains(group)
                GroupHeading(name: group, threads: run.threads, open: open) { turn(group) }
                if open { ForEach(run.threads, id: \.id) { row($0).padding(.leading, 12) } }
            } else {
                ForEach(run.threads, id: \.id, content: row)
            }
        }
    }

    private func turn(_ group: String) {
        shut = closed.symmetricDifference([group]).sorted().joined(separator: "\n")
    }
}

struct FolderSection<Rows: View>: View {
    let folder: Folder
    let start: (String?) -> Void
    @ViewBuilder let rows: ([Thread]) -> Rows
    @AppStorage("shutFolders") private var shut = ""
    @Environment(Model.self) private var model

    private var key: String { folder.project ?? "none" }
    private var closed: Set<String> { Set(shut.split(separator: "\n").map(String.init)) }

    var body: some View {
        let open = Binding { !closed.contains(key) } set: { _ in
            shut = closed.symmetricDifference([key]).sorted().joined(separator: "\n")
        }
        Section(isExpanded: open) {
            rows(folder.threads)
        } header: {
            HStack(spacing: 6) {
                Badge(name: folder.name)
                Text(folder.name).lineLimit(1)
                if folder.pinned { Image(systemName: "pin.fill").imageScale(.small).foregroundStyle(Tone.faint) }
                Spacer()
                if open.wrappedValue {
                    Button("New thread in \(folder.name)", systemImage: "square.and.pencil") { start(folder.project) }.labelStyle(.iconOnly)
                } else {
                    Text("\(folder.threads.count)").foregroundStyle(Tone.faint)
                }
            }
            .contextMenu {
                if let project = folder.project {
                    Button(folder.pinned ? "Unpin project" : "Pin project", systemImage: folder.pinned ? "pin.slash" : "pin") {
                        model.tell(.project(.pin(project: project, pinned: !folder.pinned)))
                    }
                    Button("Archive project", systemImage: "archivebox") {
                        model.tell(.project(.archive(project: project, archived: true)))
                    }
                }
            }
        }
    }
}

struct GroupHeading: View {
    let name: String
    let threads: [Thread]
    let open: Bool
    let turn: () -> Void
    @Environment(Model.self) private var model
    @State private var renaming = false
    @State private var text = ""

    private var pinned: Bool { threads.contains(where: \.pinned) }
    private var settled: Bool { threads.allSatisfy(\.settled) }
    private var asleep: Bool { threads.allSatisfy { $0.snoozed != nil } }

    private var urgent: Thread? {
        [Status.approval, .failed, .working, .starting].lazy.compactMap { status in threads.first { $0.status == status } }.first
            ?? threads.first(where: \.unread)
    }

    var body: some View {
        HStack(spacing: 8) {
            Button(action: turn) {
                HStack(spacing: 8) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small).foregroundStyle(Tone.faint)
                    Text(name).font(.subheadline.weight(.semibold)).lineLimit(1)
                    Spacer()
                    if !open, let urgent {
                        StatusLabel(thread: urgent).font(.caption)
                    } else {
                        Text("\(threads.count)").font(.caption).foregroundStyle(Tone.faint)
                    }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(open ? "Closes the group" : "Opens the group")
            Menu("Group actions", systemImage: "ellipsis") { menu }.labelStyle(.iconOnly).foregroundStyle(Tone.muted)
        }
        .contextMenu { menu }
        .alert("Rename group", isPresented: $renaming) {
            TextField("Name", text: $text)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { model.tell(.shelf(.regroup(group: name, name: text))) }
        }
    }

    @ViewBuilder private var menu: some View {
        Button(pinned ? "Unpin group" : "Pin group", systemImage: pinned ? "pin.slash" : "pin") {
            let to = !pinned
            each { .pin(thread: $0, pinned: to) }
        }
        Button(settled ? "Bring back" : "Settle", systemImage: "checkmark") {
            let to = !settled
            each { .settle(thread: $0, settled: to) }
        }
        Button(asleep ? "Wake now" : "Snooze for a day", systemImage: "moon") {
            let until = asleep ? nil : now() + 86400
            each { .snooze(thread: $0, until: until) }
        }
        Button("Rename", systemImage: "pencil") { (text, renaming) = (name, true) }
        Button("Ungroup", systemImage: "folder.badge.minus") { model.tell(.shelf(.regroup(group: name, name: nil))) }
    }

    private func each(_ call: (String) -> ThreadCall) {
        for thread in threads { model.tell(.thread(call(thread.id))) }
    }
}

struct GroupMenu: View {
    let thread: Thread
    let create: () -> Void
    @Environment(Model.self) private var model

    var body: some View {
        Menu(thread.group == nil ? "Add to group" : "Group", systemImage: "folder") {
            ForEach(model.groups.filter { $0 != thread.group }, id: \.self) { group in
                Button(group) { join(group) }
            }
            Button("New group…", systemImage: "plus", action: create)
            if thread.group != nil {
                Button("Remove from group", systemImage: "folder.badge.minus") { join(nil) }
            }
        }
        if let place {
            Button("Move up", systemImage: "arrow.up") { put(above: place.up) }.disabled(place.first)
            Button("Move down", systemImage: "arrow.down") { put(above: place.down) }.disabled(place.last)
        }
    }

    private var place: (up: String?, down: String?, first: Bool, last: Bool)? {
        let run = model.sections.open.filter { $0.group == thread.group && $0.pinned == thread.pinned }
        guard run.count > 1, let at = run.firstIndex(where: { $0.id == thread.id }) else { return nil }
        let down = run.dropFirst(at + 2).first?.id
        return (at > 0 ? run[at - 1].id : nil, down, at == 0, at == run.count - 1)
    }

    private func join(_ group: String?) {
        model.tell(.shelf(.join(threads: [thread.id], group: group)))
    }

    private func put(above: String?) {
        model.tell(.shelf(.put(threads: [thread.id], pinned: thread.pinned, group: thread.group, above: above)))
    }
}
