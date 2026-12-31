import ShedFFI
import SwiftUI

/// The Git button at the top of a thread: its branch, its pull requests and what to do next.
struct GitMenu: View {
    let thread: Thread
    let git: Git?
    let changes: () -> Void
    let open: (String) -> Void
    let publish: (String) -> Void

    @ScaledMetric(relativeTo: .body) private var points = 17.0
    @Environment(\.legibilityWeight) private var weight

    var body: some View {
        let next = git.map { gitNext(git: $0, pullRequest: pulled($0, thread)) }
        let state = git.map { gitState(git: $0) } ?? "Not known yet"
        let branch = git?.branch ?? thread.branch ?? "No branch"
        let waits = next.flatMap { $0.ready && git?.files.isEmpty == true ? ", \($0.name), \($0.about)" : nil }
        Menu {
            Section {
                Button {} label: {
                    Text(git?.at.map { "\($0) · \(branch)" } ?? branch)
                    Text(state)
                    Image(systemName: "arrow.triangle.branch")
                }
                .disabled(true)
            }
            PullItems(thread: thread, git: git, open: open)
            Section {
                Button(action: changes) {
                    Text(next?.name ?? "Commit")
                    Text(next?.about ?? state)
                    Image(systemName: "arrow.up.circle")
                }
                .disabled(next?.ready != true)
                Button("Changes", systemImage: "plus.forwardslash.minus", action: changes)
                if let git, git.repo, git.remote == nil, git.at == nil, let project = thread.project {
                    Button("Publish repository", systemImage: "square.and.arrow.up") { publish(project) }
                }
            }
        } label: {
            Label { Text("Git") } icon: { Image(uiImage: sign(dot: next?.loose == true)) }
        }
        .menuOrder(.fixed)
        .accessibilityLabel("Git, \(state)\(waits ?? "")")
    }

    private static var signs: [String: UIImage] = [:]

    /// The sign with its dot as one picture. A label of only a title and a picture is a button of the bar itself, which opens
    /// its menu after a long press at the largest text too; it shows no other views, and says no accessibility value.
    /// Its size and weight follow the text as those of the signs beside it do. A picture is drawn once, so that the bar
    /// sees no new button while the conversation changes.
    private func sign(dot: Bool) -> UIImage {
        let key = "\(dot) \(min(points, 21)) \(weight == .bold)"
        if let known = Self.signs[key] { return known }
        let look = UIImage.SymbolConfiguration(pointSize: min(points, 21), weight: weight == .bold ? .bold : .regular, scale: .large)
        guard let branch = UIImage(systemName: "arrow.triangle.branch", withConfiguration: look) else { return UIImage() }
        let size = CGSize(width: branch.size.width + 4, height: branch.size.height + 6)
        let drawn = UIGraphicsImageRenderer(size: size).image { _ in
            branch.draw(at: CGPoint(x: 0, y: 3))
            if dot { UIBezierPath(ovalIn: CGRect(x: size.width - 7, y: 0, width: 7, height: 7)).fill() }
        }
        let picture = drawn.withRenderingMode(.alwaysTemplate)
        Self.signs[key] = picture
        return picture
    }
}

/// Whether the repository that is looked at has its pull request.
func pulled(_ git: Git, _ thread: Thread?) -> Bool {
    let one = git.repos.first { $0.name == git.at }
    return one.map { $0.pullRequest != nil } ?? (thread?.pullRequest != nil)
}

/// The pull requests of a thread in a menu, its own first.
struct PullItems: View {
    let thread: Thread
    let git: Git?
    let open: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.openURL) private var openURL

    var body: some View {
        let all = threadPulls(thread: thread)
        if !all.isEmpty {
            Section {
                ForEach(all, id: \.link) { pull in
                    if pull.link == thread.pullRequest { own(pull) } else { linked(pull) }
                }
            }
        }
    }

    @ViewBuilder private func own(_ pull: Pull) -> some View {
        Button { show(pull, pullPlace(thread: thread, git: git)) } label: { words(pull) }
        if pull.state ?? "open" == "open", thread.parent == nil {
            Button(thread.watched ? "Stop watching" : "Watch", systemImage: thread.watched ? "eye.slash" : "eye") {
                model.tell(.git(.watch(thread: thread.id, on: !thread.watched)))
            }
            .accessibilityHint("The agent hears of checks, comments and conflicts")
        }
        web(pull)
    }

    private func linked(_ pull: Pull) -> some View {
        Menu {
            Button("Open", systemImage: "arrow.triangle.pull") { show(pull, pull.place) }
            web(pull)
            Button("Remove this link", systemImage: "xmark", role: .destructive) { model.tell(.git(.unlink(thread: thread.id, link: pull.link))) }
        } label: { words(pull) }
    }

    @ViewBuilder private func words(_ pull: Pull) -> some View {
        Text(pull.name.hasPrefix("#") ? "Pull request \(pull.name)" : pull.name)
        Text([pull.state?.capitalized ?? "State not known yet", pull.link == thread.pullRequest ? "" : pull.title].filter { !$0.isEmpty }.joined(separator: " · "))
        Image(systemName: "arrow.triangle.pull")
    }

    @ViewBuilder private func web(_ pull: Pull) -> some View {
        if let link = safeLink(pull.link) {
            SwiftUI.Link(destination: link) { Label("Open on the web", systemImage: "arrow.up.right") }
        }
    }

    private func show(_ pull: Pull, _ place: String?) {
        if let place { open(place) } else if let link = safeLink(pull.link) { openURL(link) }
    }
}
