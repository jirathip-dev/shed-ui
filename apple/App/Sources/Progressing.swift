import ActivityKit
import ShedFFI
import WidgetKit

extension Glance {
    static func show(_ snapshot: Snapshot?, threads: [Thread] = []) {
        guard let snapshot else {
            forget()
            Given.forgetAll()
            return WidgetCenter.shared.reloadAllTimelines()
        }
        let old = load()
        var next = Glance(meters: old?.meters ?? [])
        let names = Dictionary(snapshot.projects.map { ($0.id, $0.name) }) { $1 }
        next.lines = threads
            .filter { !$0.archived && !$0.settled && $0.parent == nil }
            .sorted { $0.updated > $1.updated }
            .prefix(60)
            .map { thread in
                Line(
                    id: thread.id, title: thread.title, project: thread.project.flatMap { names[$0] } ?? folderName(path: thread.cwd),
                    state: State(thread), since: Date(timeIntervalSince1970: Double(thread.workingSince ?? thread.updated)), doing: Doing(thread)
                )
            }
        guard next.lines != old?.lines || Date.now.timeIntervalSince(old?.read ?? .distantPast) > 60 else { return }
        next.save()
        if next.lines.map(\.steady) != old?.lines.map(\.steady) { WidgetCenter.shared.reloadAllTimelines() }
    }

    static func measure(_ page: Sheet) {
        guard var glance = load() else { return }
        glance.meters = page.parts.compactMap { part in
            guard case let .fact(row) = part, let percent = row.meter else { return nil }
            return Meter(name: row.title, about: row.about, percent: Int(percent))
        }
        glance.save()
        WidgetCenter.shared.reloadTimelines(ofKind: "limits")
    }
}

extension Glance.State {
    init(_ thread: Thread) {
        self = switch threadStand(thread: thread).stand {
        case .needsYou: .asking
        case .failed: .failed
        case .done: thread.unread && thread.finished != nil ? .done : .quiet
        case .stopped: .quiet
        case .starting, .working, .reading, .writing, .testing, .reviewing: .working
        }
    }
}

extension Glance.Doing {
    init?(_ thread: Thread) {
        let standing = threadStand(thread: thread)
        let deed: Glance.Deed? = switch standing.stand {
        case .reading: .reading
        case .writing: .writing
        case .testing: .testing
        case .reviewing: .reviewing
        case .working: .working
        case .needsYou, .failed, .starting, .done, .stopped: nil
        }
        guard let deed else { return nil }
        self.init(deed: deed, since: Date(timeIntervalSince1970: Double(standing.since)))
    }
}

final class Progressing {
    static let shared = Progressing()
    static let key = "progress"
    private var shown: Effort.ContentState?

    func follow(_ glance: Glance?) {
        let lines = glance?.news.filter(\.state.busy) ?? []
        let running = !Self.running.isEmpty
        guard UserDefaults.standard.bool(forKey: Self.key), !lines.isEmpty else {
            guard running else { return }
            let left = glance?.lines.filter { line in shown?.lines.contains { $0.id == line.id } == true } ?? []
            shown = nil
            let last = ActivityContent(state: Effort.ContentState(lines: left, more: 0), staleDate: nil)
            Task { await Self.end(last, at: left.isEmpty ? .immediate : .after(.now + 15 * 60)) }
            return
        }
        let state = Effort.ContentState(lines: Array(lines.prefix(3)), more: max(0, lines.count - 3))
        guard state != shown else { return }
        shown = state
        let content = ActivityContent(state: state, staleDate: .now + Glance.fresh)
        if running {
            Task { await Self.update(content) }
        } else if ActivityAuthorizationInfo().areActivitiesEnabled {
            _ = try? Activity.request(attributes: Effort(), content: content)
        }
    }
    private nonisolated static var running: [Activity<Effort>] {
        Activity<Effort>.activities.filter { $0.activityState == .active || $0.activityState == .stale }
    }

    @concurrent private nonisolated static func update(_ content: ActivityContent<Effort.ContentState>) async {
        for one in running { await one.update(content) }
    }

    @concurrent private nonisolated static func end(
        _ content: ActivityContent<Effort.ContentState>, at policy: ActivityUIDismissalPolicy
    ) async {
        for one in running { await one.end(content, dismissalPolicy: policy) }
    }
}
