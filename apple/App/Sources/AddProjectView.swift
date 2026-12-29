import ShedFFI
import SwiftUI

struct AddProjectView: View {
    var done: (Project) -> Void = { _ in }
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var size
    @State private var path: [Step] = []
    @State private var found: Found?
    @State private var why: String?
    @State private var query = ""
    @State private var old = false
    @State private var turn = 0
    @State private var busy: Busy?
    @State private var work: Task<Void, Never>?

    private enum Step: Hashable {
        case folder(String?)
        case form(ProjectForm.Way)
    }

    private enum Busy: Hashable {
        case folder(String)
        case form(ProjectForm.Way)
    }

    private var host: String { model.snapshot?.host ?? "your computer" }
    private var large: Bool { size.isAccessibilitySize }
    private var still: Bool { busy != nil || model.link != .online }

    private var adding: String? {
        if case let .folder(path) = busy { path } else { nil }
    }

    private var shown: [Dir] {
        let all = found?.projects ?? []
        return query.isEmpty ? all : all.filter { $0.shown.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if large {
                    Section { if let making { progress(making) } else { tiles } }
                    Section { empty }.listRowBackground(Color.clear)
                }
                if model.link != .online, found != nil { LinkRow().font(.footnote) }
                Section {
                    ForEach(shown, id: \.path) { dir in
                        Button { add(dir) } label: { DirRow(dir: dir, busy: adding == dir.path) }.disabled(still)
                    }
                } header: {
                    if !shown.isEmpty { heading }
                } footer: {
                    if let found, !shown.isEmpty { Text(found.all ? Self.reach : Self.early) }
                }
            }
            .overlay { if !large { empty } }
            .modifier(Graphite())
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Filter projects")
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .refreshable { await look() }
            .safeAreaInset(edge: .bottom) { if !large { ways } }
            .navigationTitle("Add project")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(busy == nil ? "Cancel" : "Close", role: .cancel, action: close)
                }
            }
            .navigationDestination(for: Step.self) { step in
                switch step {
                case let .folder(at):
                    BrowseView(at: at, adding: adding, still: still, open: { path.append(.folder($0)) }, back: back, add: add).id(at)
                case let .form(way): ProjectForm(way: way, busy: busy == .form(way), still: still) { run(.form(way), $0) }
                }
            }
        }
        .task(id: model.link) {
            guard model.link == .online else { return (old, turn) = (true, turn + 1) }
            if found == nil || old { await look() }
        }
        .onDisappear { work?.cancel() }
    }

    private static let reach = "The search goes five folders deep. On a Mac it leaves out Documents, Desktop, Downloads and cloud folders. "
        + "Browse finds the others."
    private static let early = "The search stopped early, so some may be missing. Browse finds the others."

    private var heading: some View {
        ViewThatFits(in: .horizontal) {
            HStack {
                Text("Git projects on \(host)").fixedSize()
                Spacer()
                Text("Newest first").fixedSize()
            }
            Text("Git projects on \(host), newest first")
        }
        .textCase(nil)
    }

    @ViewBuilder private var empty: some View {
        if let found {
            if found.projects.isEmpty {
                ContentUnavailableView("No Git projects found", systemImage: "folder", description: Text(found.all ? "Browse the folders, clone one or start a new one." : Self.early))
            } else if shown.isEmpty {
                ContentUnavailableView("Nothing found for “\(query)”", systemImage: "magnifyingglass", description: Text(found.all ? Self.reach : Self.early))
            }
        } else if model.link != .online {
            Unreached()
        } else if let why {
            ContentUnavailableView {
                Label("The projects could not be found", systemImage: "folder.badge.questionmark")
            } description: {
                Text(why)
                Text("Clone, New and Type a path still work.")
            } actions: {
                Button("Try again", systemImage: "arrow.clockwise") { Task { await look() } }.buttonStyle(.bordered)
            }
        } else {
            ProgressView("Looking for projects…").frame(maxWidth: .infinity)
        }
    }

    private var making: String? {
        guard case let .form(way) = busy else { return nil }
        return way == .clone ? "Cloning the project…" : "Adding the project…"
    }

    private func progress(_ text: String) -> some View {
        HStack(spacing: 10) {
            ProgressView()
            Text(text)
        }
        .frame(maxWidth: .infinity, minHeight: 56)
    }

    private var ways: some View {
        Group {
            if let making {
                progress(making).modifier(Raised())
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { tiles }
                    LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) { tiles }
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    @ViewBuilder private var tiles: some View {
        tile("Browse", "folder", .folder(nil))
        tile("Clone", "square.and.arrow.down", .form(.clone))
        tile("New, empty", "plus", .form(.new))
        tile("Type a path", "terminal", .form(.folder))
    }

    @ViewBuilder private func tile(_ name: String, _ symbol: String, _ step: Step) -> some View {
        if large {
            Button { path.append(step) } label: { Label(name, systemImage: symbol) }.disabled(still)
        } else {
            Button { path.append(step) } label: {
                VStack(spacing: 5) {
                    Image(systemName: symbol)
                    Text(name).font(.caption.weight(.medium)).lineLimit(1).fixedSize()
                }
                .frame(maxWidth: .infinity, minHeight: 56)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .modifier(Raised())
            .disabled(still)
        }
    }

    private func look() async {
        guard model.link == .online else { return }
        turn += 1
        let mine = turn
        do {
            let answer = try await model.attempt(.project(.find))
            guard mine == turn, !Task.isCancelled, case let .found(new) = answer else { return }
            (found, why, old) = (new, nil, false)
        } catch {
            guard mine == turn, !Task.isCancelled else { return }
            if found == nil { why = model.message(error) } else { model.trouble = model.message(error) }
        }
    }

    private func back(_ above: [String]) {
        path = [.folder(nil)] + above.map { .folder($0) }
    }

    private func add(_ dir: Dir) { run(.folder(dir.path), .add(path: dir.path)) }

    private func run(_ what: Busy, _ call: ProjectCall) {
        guard busy == nil else { return }
        busy = what
        work = Task {
            do {
                let answer = try await model.attempt(.project(call))
                guard !Task.isCancelled else { return }
                if case let .project(project) = answer { return finish(project) }
            } catch is CancellationError {
            } catch {
                if !Task.isCancelled { model.trouble = model.message(error) }
            }
            busy = nil
        }
    }

    private func close() {
        work?.cancel()
        dismiss()
    }

    private func finish(_ project: Project) {
        done(project)
        dismiss()
    }
}

struct Unreached: View {
    @Environment(Model.self) private var model

    var body: some View {
        if [.connecting, .online].contains(model.link) {
            ProgressView("Connecting…").frame(maxWidth: .infinity)
        } else if model.link == .unpaired {
            ContentUnavailableView {
                Label("This device is no longer paired", systemImage: "lock")
            } actions: {
                Button("Pair again") { model.disconnect() }.buttonStyle(.bordered)
            }
        } else {
            ContentUnavailableView {
                Label("\(model.snapshot?.host ?? "Your computer") cannot be reached", systemImage: "desktopcomputer")
            } description: {
                Text("It may be asleep or turned off.")
            } actions: {
                Button("Try again", systemImage: "arrow.clockwise") { model.wake() }.buttonStyle(.bordered)
            }
        }
    }
}

struct DirRow: View {
    let dir: Dir
    var busy = false
    var inside = false

    private var about: String {
        guard inside else { return dir.shown }
        if dir.git { return "Git project" }
        return switch dir.folders {
        case nil: ""
        case 0: "No folders in it"
        case 1: "1 folder"
        case let count?: "\(count) folders"
        }
    }

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: dir.git ? "arrow.triangle.branch" : "folder").foregroundStyle(Tone.muted).frame(width: 22)
            VStack(alignment: .leading, spacing: 2) {
                Text(dir.name).fontWeight(.medium).foregroundStyle(Tone.fg)
                HStack(spacing: 4) {
                    if !about.isEmpty { Text(about).truncationMode(.head) }
                    if inside, let used = dir.used {
                        if !about.isEmpty { Text("·") }
                        Age(then: used)
                    }
                }
                .font(.footnote)
                .foregroundStyle(Tone.muted)
                .lineLimit(1)
            }
            Spacer(minLength: 8)
            if busy {
                ProgressView()
            } else if dir.added != nil {
                Text("Added").font(.footnote).foregroundStyle(Tone.muted)
            } else if !inside, let used = dir.used {
                Age(then: used).font(.footnote).foregroundStyle(Tone.muted)
            }
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

struct BrowseView: View {
    let at: String?
    let adding: String?
    let still: Bool
    let open: (String) -> Void
    let back: ([String]) -> Void
    let add: (Dir) -> Void
    @Environment(Model.self) private var model
    @State private var inside: Inside?
    @State private var why: String?
    @State private var slow = false
    @State private var old = false
    @State private var turn = 0

    var body: some View {
        List {
            if let inside {
                if model.link != .online { LinkRow().font(.footnote) }
                if !inside.above.isEmpty { crumbs(inside).listRowBackground(Color.clear).listRowSeparator(.hidden) }
                Section {
                    ForEach(inside.folders, id: \.name, content: row)
                } footer: {
                    Text("Only folders inside your home folder. Hidden ones are left out.")
                }
            }
        }
        .listSectionSpacing(.compact)
        .overlay { empty }
        .modifier(Graphite())
        .safeAreaInset(edge: .bottom) { if let inside, !inside.above.isEmpty { own(inside) } }
        .ignoresSafeArea(.keyboard)
        .navigationTitle(inside.map(name) ?? "")
        .navigationSubtitle(model.snapshot?.host ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: model.link) {
            guard model.link == .online else { return (old, turn) = (true, turn + 1) }
            if inside == nil || old { await look() }
        }
        .task { slow = (try? await Task.sleep(for: .seconds(4))) != nil }
    }

    @ViewBuilder private var empty: some View {
        if let inside {
            if inside.folders.isEmpty { ContentUnavailableView("No folders in it", systemImage: "folder") }
        } else if model.link != .online {
            Unreached()
        } else if let why {
            ContentUnavailableView {
                Label("This folder cannot be opened", systemImage: "folder.badge.questionmark")
            } description: {
                Text(why)
            } actions: {
                Button("Try again") { Task { await look() } }.buttonStyle(.bordered)
            }
        } else {
            ProgressView {
                if slow { Text("Your computer may be asking for permission to open this folder").multilineTextAlignment(.center).padding(.horizontal, 32) }
            }
        }
    }

    private func name(_ inside: Inside) -> String {
        inside.above.isEmpty ? "Home folder" : uploadName(upload: inside.path)
    }

    private func crumbs(_ inside: Inside) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(Array(inside.above.enumerated()), id: \.element.path) { at, entry in
                    Button(at == 0 ? "Home folder" : entry.name) { back(inside.above[1..<(at + 1)].map(\.path)) }
                        .foregroundStyle(Tone.muted)
                        .frame(minHeight: 36)
                    Image(systemName: "chevron.right").imageScale(.small).foregroundStyle(Tone.faint).accessibilityHidden(true)
                }
                Text(name(inside)).fontWeight(.semibold)
            }
            .font(.subheadline)
        }
        .scrollIndicators(.hidden)
        .defaultScrollAnchor(.trailing)
        .defaultScrollAnchor(.leading, for: .alignment)
        .buttonStyle(.borderless)
    }

    private func row(_ dir: Dir) -> some View {
        HStack {
            Button { open(dir.path) } label: { DirRow(dir: dir, inside: true) }.buttonStyle(.plain).disabled(model.link != .online)
            if dir.git, dir.added == nil {
                Button(adding == dir.path ? "Adding…" : "Add") { add(dir) }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(still)
                    .accessibilityLabel("Add \(dir.name)")
            } else if dir.added == nil {
                Image(systemName: "chevron.right").imageScale(.small).foregroundStyle(Tone.faint).accessibilityHidden(true)
            }
        }
    }

    private func own(_ inside: Inside) -> some View {
        Button {
            add(Dir(name: name(inside), path: inside.path, shown: inside.shown, git: false, used: nil, folders: nil, added: nil))
        } label: {
            Text(adding == inside.path ? "Adding…" : "Add “\(name(inside))” itself").frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
        .disabled(still)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    private func look() async {
        guard model.link == .online else { return }
        turn += 1
        let mine = turn
        do {
            let answer = try await model.attempt(.project(.look(path: at)))
            guard mine == turn, !Task.isCancelled, case let .inside(new) = answer else { return }
            (inside, why, old) = (new, nil, false)
        } catch {
            guard mine == turn, !Task.isCancelled else { return }
            if inside == nil { why = model.message(error) } else { model.trouble = model.message(error) }
        }
    }
}

struct ProjectForm: View {
    enum Way: Hashable { case folder, clone, new }

    let way: Way
    let busy: Bool
    let still: Bool
    let run: (ProjectCall) -> Void
    @Environment(Model.self) private var model
    @State private var publish = false
    @State private var place = ""
    @State private var parent = "~/Projects"

    private var named: String { place.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var title: String {
        switch way {
        case .folder: "Type a path"
        case .clone: "Clone"
        case .new: "New, empty"
        }
    }

    var body: some View {
        Form {
            Section {
                TextField(way == .folder ? "~/Projects/app" : way == .clone ? "Repository address" : "Name", text: $place)
                if way != .folder { TextField(way == .clone ? "Clone into" : "Create in", text: $parent) }
                if way == .new { Toggle("Also as a private repository on GitHub", isOn: $publish).tint(Tone.ok) }
            } footer: {
                Text("Folders are on \(model.snapshot?.host ?? "your computer").")
            }
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .disabled(busy)
        }
        .modifier(Graphite())
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(busy ? "Adding…" : "Add", action: add).disabled(still || named.isEmpty)
            }
        }
    }

    private func add() {
        switch way {
        case .folder: run(.add(path: named))
        case .clone: run(.clone(url: named, parent: parent))
        case .new: run(.new(name: named, parent: parent, publish: publish))
        }
    }
}
