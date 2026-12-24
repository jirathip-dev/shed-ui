import Foundation
import Observation
import ShedFFI
import UIKit

typealias Thread = ShedFFI.Thread
typealias Link = ShedFFI.Link
typealias Entry = ShedFFI.Entry
typealias Port = ShedFFI.Port

nonisolated final class Bell: Listener {
    let rings: AsyncStream<Void>
    private let ring: AsyncStream<Void>.Continuation

    init() {
        (rings, ring) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
    }

    func changed() {
        ring.yield()
    }
}

@Observable
final class Model {
    private(set) var service: Service?
    private(set) var link = Link.connecting
    private(set) var snapshot: Snapshot?
    private(set) var sections = Sections(open: [], working: [], settled: [], snoozed: [])
    private(set) var conversation: Conversation?
    private(set) var screen: Screen?
    private(set) var git: Git?
    var query = "" { didSet { sort() } }
    var project: String? { didSet { sort() } }
    var trouble: String?
    var notice: String?
    var wanted: String?
    var drafts: [String: String] = [:]
    var sheets = 0

    private(set) var current: String?
    private var unfolded: Set<UInt64> = []
    private var terminal: String?
    private var connection: Connection?
    private var following: Task<Void, Never>?

    init() {
        Alerts.shared.open = { [weak self] in self?.wanted = $0 }
        Alerts.shared.start()
        if let saved = Service.load() {
            connect(to: saved)
        }
    }

    func pair(address: String, code: String, name: String) async throws {
        let paired = try await Task.detached { try ShedFFI.pair(url: address, code: code, name: name) }.value
        let service = Service(url: address, token: paired.token, host: paired.host)
        try service.save()
        connect(to: service)
    }

    func disconnect() {
        following?.cancel()
        (following, connection, service, snapshot, conversation, current) = (nil, nil, nil, nil, nil, nil)
        link = .connecting
        Service.forget()
    }

    func wake() {
        if link != .online {
            connection?.retry()
        }
    }

    private func connect(to service: Service) {
        let bell = Bell()
        do {
            connection = try Connection.open(url: service.url, token: service.token, listener: bell)
        } catch {
            trouble = message(error)
            return
        }
        self.service = service
        following = Task { [weak self] in
            for await _ in bell.rings {
                self?.refresh()
                try? await Task.sleep(for: .milliseconds(50))
            }
        }
    }

    private func refresh() {
        guard let connection else { return }
        link = connection.link()
        let latest = connection.snapshot()
        if latest != snapshot, link == .online || !latest.host.isEmpty {
            snapshot = latest
            Alerts.tell(latest.threads, except: UIApplication.shared.applicationState == .active ? current : nil)
            sort()
        }
        read()
        if let terminal {
            screen = connection.screen(terminal: terminal)
        }
    }

    private func sort() {
        sections = connection?.sections(query: query, project: project) ?? sections
    }

    private func read() {
        guard let connection, let current else { return }
        let latest = connection.thread(id: current, unfolded: Array(unfolded))
        if latest != conversation {
            conversation = latest
        }
    }

    @discardableResult
    func ask(_ command: Command) async -> Answer? {
        do {
            return try await attempt(command)
        } catch is CancellationError {
            return nil
        } catch {
            trouble = message(error)
            return nil
        }
    }

    func attempt(_ command: Command) async throws -> Answer {
        guard let connection else { throw Trouble.Offline(message: "Not connected") }
        return try await connection.ask(command: command)
    }

    func upload(name: String, bytes: Data) async -> String? {
        await reach { try await $0.upload(name: name, bytes: bytes) }
    }

    func download(_ upload: String) async -> Data? {
        try? await connection?.download(upload: upload)
    }

    func address(_ typed: String) async -> (asked: URL, way: URL)? {
        guard let address = webAddress(typed: typed), let asked = URL(string: address) else { return nil }
        guard let way = await reach({ try await $0.reach(address: address) }).flatMap(URL.init(string:)) else { return nil }
        return (asked, way)
    }

    func file(thread: String, path: String) async -> Data? {
        await reach { try await $0.file(thread: thread, path: path) }
    }

    private func reach<T: Sendable>(_ work: (Connection) async throws -> T) async -> T? {
        guard let connection else { return nil }
        do {
            return try await work(connection)
        } catch {
            if !Task.isCancelled { trouble = message(error) }
            return nil
        }
    }

    func look() async {
        Alerts.plan()
        wake()
        for _ in 0 ..< 20 where link != .online {
            try? await Task.sleep(for: .milliseconds(500))
        }
        refresh()
    }

    func tell(_ command: Command) {
        Task { await ask(command) }
    }

    func open(_ id: String) async {
        if current != id {
            leave()
            (current, unfolded, git) = (id, [], nil)
        }
        await ask(.thread(.open(thread: id)))
        read()
        await refreshGit()
    }

    func leave() {
        if let current {
            connection?.close(thread: current)
        }
        (current, conversation, git) = (nil, nil, nil)
    }

    func asides(of thread: String) -> [Thread] {
        snapshot == nil ? [] : connection?.asides(thread: thread) ?? []
    }

    func toggle(_ row: UInt64) {
        if unfolded.remove(row) == nil {
            unfolded.insert(row)
        }
        read()
    }

    func refreshGit() async {
        guard let current else { return }
        if case let .git(state)? = try? await attempt(.git(.status(thread: current))), self.current == current {
            git = state
        }
    }

    func ship(_ command: Command) async -> Bool {
        guard let answer = await ask(command) else { return false }
        if case let .git(state) = answer {
            git = state
        } else {
            await refreshGit()
        }
        return true
    }

    func watch(_ name: String?) async {
        (terminal, screen) = (name, nil)
        if let name {
            await ask(.terminal(.watch(terminal: name)))
        }
    }

    func project(of thread: Thread) -> String {
        let named = snapshot?.projects.first { $0.id == thread.project }?.name
        return named ?? thread.cwd.split(separator: "/").last.map(String.init) ?? "No project"
    }

    func agent(_ id: String?) -> Agent? {
        snapshot?.agents.first { $0.id == id }
    }

    func modelName(_ agent: String?, _ model: String?) -> String {
        guard let model else { return "Default model" }
        return self.agent(agent)?.models.first { $0.id == model }?.name ?? model
    }

    func message(_ error: any Error) -> String {
        switch error {
        case let Trouble.Unpaired(message), let Trouble.Offline(message), let Trouble.Refused(message): message
        default: error.localizedDescription
        }
    }
}
