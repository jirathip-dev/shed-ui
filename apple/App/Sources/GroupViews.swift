import ShedFFI
import SwiftUI

struct ProjectHeading: View {
    let part: ListPart
    let open: Bool
    let start: (String?) -> Void
    @Environment(Model.self) private var model

    var body: some View {
        let project = model.snapshot?.projects.first { $0.id == part.project }
        HStack(spacing: 6) {
            Badge(name: part.name)
            Text(part.name).lineLimit(1)
            if project?.pinned == true { Image(systemName: "pin.fill").imageScale(.small).foregroundStyle(Tone.faint) }
            Spacer()
            if open, project != nil || part.project == nil {
                Button("New thread in \(part.name)", systemImage: "square.and.pencil") { start(part.project) }.labelStyle(.iconOnly)
            } else {
                Text("\(part.count)").foregroundStyle(Tone.faint)
            }
        }
        .contextMenu {
            if let project {
                Button(project.pinned ? "Unpin project" : "Pin project", systemImage: project.pinned ? "pin.slash" : "pin") {
                    model.tell(.project(.pin(project: project.id, pinned: !project.pinned)))
                }
                Button("Archive project", systemImage: "archivebox") {
                    model.tell(.project(.archive(project: project.id, archived: true)))
                }
            }
        }
    }
}

struct GroupHeading: View {
    let part: ListPart
    let open: Bool
    let turn: () -> Void
    @Environment(Model.self) private var model
    @State private var renaming = false
    @State private var text = ""

    private var threads: [Thread] {
        let away: [ListKind] = [.control, .snoozed, .settled]
        return model.parts.filter { !away.contains($0.kind) }.flatMap(\.threads)
            .filter { $0.group == part.name && !$0.settled && $0.snoozed == nil }
    }

    var body: some View {
        HStack(spacing: 8) {
            Button(action: turn) {
                HStack(spacing: 8) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small).foregroundStyle(Tone.faint)
                    ViewThatFits(in: .horizontal) {
                        ForEach([4, 3, 2, 1], id: \.self) { title(badges: $0).fixedSize() }
                        title(badges: 0)
                    }
                    Spacer(minLength: 4)
                    HStack(spacing: 6) {
                        if part.working > 0 { Label("\(part.working)", systemImage: "circle.dotted").foregroundStyle(Tone.info) }
                        Text("\(part.count)").foregroundStyle(Tone.faint)
                    }
                    .font(.caption.monospacedDigit())
                    .labelStyle(.titleAndIcon)
                    .fixedSize()
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(
                "\(part.name), \(part.count) threads, \(part.working) working, in \(part.repos.map(\.name).joined(separator: ", "))"
            )
            .accessibilityHint(open ? "Closes the group" : "Opens the group")
            Menu("Group actions", systemImage: "ellipsis") { menu }.labelStyle(.iconOnly).foregroundStyle(Tone.muted)
        }
        .contextMenu { menu }
        .alert("Rename group", isPresented: $renaming) {
            TextField("Name", text: $text)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { model.tell(.shelf(.regroup(group: part.name, name: text))) }
        }
    }

    private func title(badges: Int) -> some View {
        HStack(spacing: 8) {
            Text(part.name).font(.subheadline.weight(.semibold))
            HStack(spacing: 3) { ForEach(part.repos.prefix(badges), id: \.name) { Badge(name: $0.name) } }
        }
    }

    @ViewBuilder private var menu: some View {
        let shown = threads
        let ids = shown.map(\.id)
        let pinned = shown.allSatisfy(\.pinned)
        let many = ids.count == 1 ? "1 thread" : "\(ids.count) threads"
        Button(pinned ? "Unpin group" : "Pin group", systemImage: pinned ? "pin.slash" : "pin") {
            each(ids) { .pin(thread: $0, pinned: !pinned) }
        }
        Button("Settle \(many)", systemImage: "checkmark") { each(ids) { .settle(thread: $0, settled: true) } }
        Button("Snooze \(many) for a day", systemImage: "moon") {
            let until = now() + 86400
            each(ids) { .snooze(thread: $0, until: until) }
        }
        let run = model.parts.filter { $0.kind == .group }.map(\.name)
        if run.count > 1, let at = run.firstIndex(of: part.name) {
            Button("Move group up", systemImage: "arrow.up") { arrange(above: run[max(at, 1) - 1]) }.disabled(at == 0)
            Button("Move group down", systemImage: "arrow.down") { arrange(above: run.dropFirst(at + 2).first) }
                .disabled(at == run.count - 1)
        }
        Button("Rename", systemImage: "pencil") { (text, renaming) = (part.name, true) }
        Button("Ungroup", systemImage: "folder.badge.minus") { model.tell(.shelf(.regroup(group: part.name, name: nil))) }
    }

    private func arrange(above: String?) {
        model.tell(.shelf(.arrange(group: part.name, above: above)))
    }

    private func each(_ ids: [String], _ call: (String) -> ThreadCall) {
        for id in ids { model.tell(.thread(call(id))) }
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
        let run = model.parts.first { [.pinned, .group].contains($0.kind) && $0.threads.contains { $0.id == thread.id } }?.threads ?? []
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
