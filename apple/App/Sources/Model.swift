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
    private(set) var waiting: [Waiting] = []
    var given: Given?
    var query = "" { didSet { sort() } }
    var project: String? { didSet { sort() } }
    private(set) var parts: [ListPart] = []
    private(set) var raised: [Thread] = []
    var order = Model.keptOrder {
        didSet {
            UserDefaults.standard.set("\(order)", forKey: "listOrder")
            sort()
        }
    }
    var place: String??
    var trouble: String?
    var notice: String?
    var wanted: String?
    var aimed: Aimed?
    var goal: UInt64?
    private(set) var hits: [Hit] = []
    var drafts: [String: String] = [:]
    @ObservationIgnored private var attached: [String: Attachments] = [:]
    var sheets = 0

    private(set) var current: String?
    private var unfolded: Set<UInt64> = []
    private var bare = false
    private var terminal: String?
    private var away = false
    var viewer: UUID?
    private var connection: Connection?
    private var following: Task<Void, Never>?
    private var collecting = false
    private var told = false
    private var tiling = false
    private var tiledAgain = false
    private var offered: Set<String> = []
    var edits: [[String]: Edit] = [:]

    init() {
        Alerts.shared.open = { [weak self] in self?.wanted = $0 }
        Alerts.shared.start()
        Pushes.look = { [weak self] in await self?.look() }
        Pushes.ask = { [weak self] in try? await self?.attempt($0) }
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
        (link, waiting, drafts, attached) = (.connecting, [], [:], [:])
        try? FileManager.default.removeItem(at: Self.folder)
        Glance.show(nil)
        Progressing.shared.follow(nil)
        Tile.forgetAll()
        Pushes.forget()
        Service.forget()
    }

    private static let folder = URL.applicationSupportDirectory.appending(path: "service")

    func keep() { connection?.keep() }

    func alone(_ work: () async -> Void) async {
        guard !tiling else { return tiledAgain = true }
        tiling = true
        repeat {
            tiledAgain = false
            await work()
        } while tiledAgain
        tiling = false
    }

    func post(_ command: Command, files: [Packed] = [], once: String? = nil) async throws -> Answer? {
        guard let connection else { throw Trouble.Offline(message: "Not connected") }
        return try await connection.post(command: command, files: files, once: once)
    }

    func later(_ command: Command) {
        Task {
            do { _ = try await post(command) } catch { trouble = message(error) }
        }
    }

    func takeBack(_ letter: Waiting) {
        do { try connection?.takeBack(id: letter.id) } catch { trouble = message(error) }
    }

    func collect() async {
        guard snapshot != nil, !collecting else { return }
        collecting = true
        defer { collecting = false }
        for given in Given.all() where !offered.contains(given.id) {
            guard let thread = given.note.thread, snapshot?.threads.contains(where: { $0.id == thread }) == true else {
                if self.given == nil {
                    self.given = given
                    offered.insert(given.id)
                }
                continue
            }
            let send = Command.thread(.send(thread: thread, text: given.note.text, files: [], now: false))
            do {
                _ = try await post(send, files: given.files.map { Packed(name: $0.name, bytes: $0.bytes) }, once: given.id)
                given.forget()
            } catch Trouble.Refused(let message) {
                given.renew()
                trouble = message
            } catch {
                trouble = message(error)
            }
        }
    }

    func wake() {
        if link != .online {
            connection?.retry()
        }
    }

    private func connect(to service: Service) {
        let bell = Bell()
        do {
            connection = try Connection.open(url: service.url, token: service.token, folder: Self.folder.path, listener: bell)
        } catch {
            trouble = message(error)
            return
        }
        self.service = service
        if let lost = connection?.lost() { trouble = lost }
        refresh()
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
        waiting = connection.waiting()
        if latest != snapshot, link == .online || !latest.host.isEmpty {
            let first = snapshot == nil
            (snapshot, raised) = (latest, connection.raised())
            if first { Task { await collect(); await tile() } }
            if link == .online {
                let there = Set(latest.threads.map(\.id))
                attached = attached.filter { there.contains($0.key) || $0.key == current }
            }
            told = false
            Glance.show(latest, threads: raised)
            Progressing.shared.follow(Glance.load())
            sort()
        }
        if link == .online, !told {
            told = true
            Alerts.tell(latest.threads, except: UIApplication.shared.applicationState == .active ? current : nil)
        }
        read()
        if let terminal {
            screen = connection.screen(terminal: terminal)
        }
    }

    var groups: [String] { connection?.groups() ?? [] }

    private func sort() {
        sections = connection?.sections(query: query, project: query.isEmpty ? project : nil) ?? sections
        parts = connection?.parts(query: "", project: project, order: order) ?? parts
    }

    private static var keptOrder: ListOrder {
        let kept = UserDefaults.standard.string(forKey: "listOrder")
        return listOrders().first { "\($0)" == kept } ?? (UserDefaults.standard.bool(forKey: "byProject") ? .project : .state)
    }

    func reread() { read() }

    func attachments(of thread: String) -> Attachments {
        if let kept = attached[thread] { return kept }
        let new = Attachments()
        attached[thread] = new
        return new
    }

    private func read() {
        guard let connection, let current else { return }
        let latest = connection.thread(id: current, unfolded: Array(unfolded), noise: bare ? .all : Calls.now)
        if latest != conversation {
            conversation = latest
        }
    }

    func glass(_ id: String, after mark: String) async throws -> Seen? {
        guard let connection else { throw Trouble.Offline(message: "Not connected") }
        return try await connection.glass(id: id, mark: mark)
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

    func picture(_ path: String) async -> Data? {
        guard let thread = conversation?.thread.id else { return nil }
        return try? await connection?.file(thread: thread, path: path)
    }

    func seek() async {
        let asked = query
        guard asked.count > 2 else {
            hits = []
            return
        }
        try? await Task.sleep(for: .milliseconds(250))
        guard !Task.isCancelled else { return }
        if case let .hits(found)? = try? await attempt(.shelf(.seek(query: asked))), asked == query { hits = found }
    }

    func find(_ item: UInt64) -> String? {
        let found = conversation?.rows.first { $0.key == "a\(item)" || $0.key == "u\(item)" }
        if let found { return found.key }
        bare = true
        read()
        for case let .worked(id, _, false) in conversation?.rows ?? [] { toggle(id) }
        return conversation?.rows.first { $0.key == "a\(item)" || $0.key == "u\(item)" }?.key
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

    func measure() async {
        guard link == .online, case let .page(page)? = try? await attempt(.page(.show(place: "usage/1"))) else { return }
        Glance.measure(page)
    }

    func look() async {
        Alerts.plan()
        wake()
        for _ in 0 ..< 20 where link != .online {
            try? await Task.sleep(for: .milliseconds(500))
        }
        refresh()
        await collect()
        await tile()
        await measure()
        keep()
    }

    func tell(_ command: Command) {
        Task { await ask(command) }
    }

    @discardableResult
    func open(_ id: String) async -> Bool {
        if current != id {
            leave()
            (current, unfolded, git, bare) = (id, [], nil, false)
        }
        let command = Command.thread(.open(thread: id))
        let answer = link == .online ? await ask(command) : try? await attempt(command)
        read()
        await refreshGit()
        return answer != nil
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

    func team(of thread: String) -> Team {
        let known = snapshot == nil ? nil : connection?.team(thread: thread)
        return known ?? Team(count: "", running: [], previous: [], offers: [])
    }

    func toggle(_ row: UInt64) {
        if unfolded.remove(row) == nil {
            unfolded.insert(row)
        }
        read()
    }

    func refreshGit(at repo: String? = nil) async {
        guard let current else { return }
        if case let .git(state)? = try? await attempt(.git(.status(thread: repoId(id: current, name: repo)))), self.current == current {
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

    func watch(_ name: String?, on sheet: UUID) {
        guard sheet == viewer else { return }
        if name != terminal { screen = nil }
        terminal = name
        if name == nil { viewer = nil }
        lookAgain()
    }

    func rest(_ now: Bool) {
        away = now
        lookAgain()
    }

    private func lookAgain() {
        connection?.look(terminals: away ? [] : [terminal].compactMap(\.self))
    }

    func project(of thread: Thread) -> String {
        let named = snapshot?.projects.first { $0.id == thread.project }?.name
        return named ?? folderName(path: thread.cwd)
    }

    func controlMenu(_ thread: String) -> [Action] { connection?.controlMenu(thread: thread) ?? [] }

    func writes(_ thread: String, _ text: String) { connection?.writes(thread: thread, text: text) }

    func repos(of thread: Thread) -> [String] {
        threadRepositories(thread: thread, projects: snapshot?.projects ?? []).map(\.name)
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
        case let Trouble.Unpaired(message), let Trouble.Offline(message), let Trouble.Refused(message),
            let Trouble.Unsure(message): message
        default: error.localizedDescription
        }
    }
}
