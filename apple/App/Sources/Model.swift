import Foundation
import Observation
import ShedFFI
import UIKit

typealias Thread = ShedFFI.Thread
typealias Link = ShedFFI.Link
typealias Entry = ShedFFI.Entry
typealias Port = ShedFFI.Port

nonisolated struct Goal: Equatable {
    let thread: String
    let item: UInt64
}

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
    /// The agents' own icons, by the agent's id.
    private(set) var faces: [String: Face] = [:]
    private(set) var changing: Set<String> = []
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
    private(set) var need = NeedYou(count: 0, text: "")
    private(set) var moreThreads: String?
    private(set) var steps: FirstSteps?
    private(set) var computers = Computers(all: [], short: "", light: .good, spoken: "")
    private(set) var projects: [Project] = []
    private(set) var choices: [Named] = []
    var only = UserDefaults.standard.string(forKey: "onlyComputer") {
        didSet {
            UserDefaults.standard.set(only, forKey: "onlyComputer")
            sort()
            if let connection {
                let board = connection.board(reach: scope, query: query, project: project, order: order)
                (need, moreThreads, choices) = (board.need, board.moreThreads, connection.projectChoices(reach: scope))
                if !offers(project) { project = nil }
            }
        }
    }
    private(set) var heard = UserDefaults.standard.object(forKey: "heard") as? UInt64
    var order = Model.keptOrder {
        didSet {
            UserDefaults.standard.set("\(order)", forKey: "listOrder")
            sort()
        }
    }
    var place: String??
    var trouble: String?
    var notice: String?
    private var settled = UserDefaults.standard.stringArray(forKey: "leftAtWork") ?? []
    var wanted: String?
    var aimed: Aimed?
    var goal: Goal?
    private(set) var hits: [Hit] = []
    var drafts: [String: String] = [:]
    var replies: [String: Reply] = [:]
    @ObservationIgnored private var attached: [String: Attachments] = [:] {
        didSet { for (thread, old) in oldValue where attached[thread] !== old { old.close() } }
    }
    var sheets = 0
    var fresh = Fresh() { didSet { if oldValue !== fresh { oldValue.attachments.close() } } }

    private(set) var current: String?
    @ObservationIgnored private var visit = 0
    private var unfolded: Set<UInt64> = []
    private var bare = false
    @ObservationIgnored private var asked: Asking?
    @ObservationIgnored private var listed: UInt64?
    @ObservationIgnored private var stale = false
    @ObservationIgnored private var reading: Task<Void, Never>?
    private var terminal: String?
    private var away = false
    var viewer: UUID?
    private var connection: Connection?
    private var following: Task<Void, Never>?
    private var collecting = false
    private var told = false
    private var offered: Set<String> = []
    var edits: [[String]: Edit] = [:]

    init() {
        Alerts.shared.open = { [weak self] in self?.wanted = $0 }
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
        faces = [:]
        (link, waiting, drafts, replies, attached) = (.connecting, [], [:], [:], [:])
        (parts, raised, need, steps, heard) = ([], [], NeedYou(count: 0, text: ""), nil, nil)
        moreThreads = nil
        (project, query, place, hits, wanted, aimed) = (nil, "", nil, [], nil, nil)
        (computers, projects, choices, only) = (Computers(all: [], short: "", light: .good, spoken: ""), [], [], nil)
        (fresh, given, goal, settled) = (Fresh(), nil, nil, [])
        for key in ["heard", "lastThread", "warnings", "leftAtWork"] { UserDefaults.standard.removeObject(forKey: key) }
        try? FileManager.default.removeItem(at: Self.folder)
        Glance.show(nil)
        Progressing.shared.follow(nil)
        Pushes.forget()
        Service.forget()
    }

    private static let folder = URL.applicationSupportDirectory.appending(path: "service")

    func keep() {
        hear()
        connection?.keep()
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
        guard let connection, snapshot != nil, !collecting else { return }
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
                _ = try await connection.post(command: send, files: given.files.map { Packed(name: $0.name, contents: .bytes(bytes: $0.bytes)) }, once: given.id)
                given.forget()
            } catch Trouble.Refused(let message) {
                guard self.connection === connection else { return }
                given.renew()
                trouble = message
            } catch {
                if self.connection === connection { trouble = message(error) }
            }
            guard self.connection === connection else { return }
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
        (listed, asked) = (nil, nil)
        if let lost = connection?.lost() { trouble = lost }
        refresh()
        following = Task { [weak self] in
            for await _ in bell.rings {
                self?.refresh()
                await self?.read()
                try? await Task.sleep(for: .milliseconds(50))
            }
        }
    }

    private func refresh() {
        guard let connection else { return }
        let before = link
        link = connection.link()
        hear(lost: before == .online && link != .online)
        waiting = connection.waiting()
        take(from: connection)
        unfilter()
        if link == .online, !told, let snapshot {
            told = true
            Alerts.tell(snapshot.threads, except: UIApplication.shared.applicationState == .active ? current : nil)
        }
        if let terminal {
            screen = connection.screen(terminal: terminal)
        }
    }

    private func take(from connection: Connection) {
        guard connection.listTurn() != listed else { return }
        let board = connection.board(reach: scope, query: query, project: project, order: order)
        let latest = board.snapshot
        guard link == .online || !latest.host.isEmpty else { return }
        listed = board.turn
        if latest != snapshot {
            let first = snapshot == nil
            if snapshot?.agents != latest.agents { faces = Face.all(latest.agents) }
            (snapshot, raised, need, steps) = (latest, board.raised, board.need, board.steps)
            moreThreads = board.moreThreads
            (sections, parts, computers) = (board.lists.sections, board.lists.parts, board.computers)
            (projects, choices) = (connection.projects(reach: .all), connection.projectChoices(reach: scope))
            if first { Task { await collect() } }
            if link == .online {
                let there = Set(latest.threads.map(\.id))
                attached = attached.filter { there.contains($0.key) || $0.key == current }
                let waits = latest.threads.filter { $0.status == .approval || $0.id == current }.map { "\($0.id)/" }
                replies = replies.filter { reply in waits.contains { reply.key.hasPrefix($0) } }
            }
            told = false
            Glance.show(latest, threads: raised)
            Progressing.shared.follow(Glance.load())
        }
    }

    private func unfilter() {
        guard link == .online, snapshot != nil else { return }
        if let chosen = only, !computers.all.contains(where: { $0.id == chosen }) { only = nil }
        if !offers(project) { project = nil }
    }

    private func offers(_ chosen: String?) -> Bool {
        chosen == nil || choices.contains { $0.id == chosen }
    }

    private func hear(lost: Bool = true) {
        guard let last = connection?.heard(), last != heard, lost || last >= (heard ?? 0) + 30 || last < (heard ?? 0) else { return }
        heard = last
        UserDefaults.standard.set(last, forKey: "heard")
    }

    var groups: [String] { connection?.groups() ?? [] }

    private var scope: Reach { only.map { .only(computer: $0) } ?? .all }

    private func sort() {
        guard let lists = connection?.lists(reach: scope, query: query, project: project, order: order) else { return }
        (sections, parts) = (lists.sections, lists.parts)
    }

    private static var keptOrder: ListOrder {
        let kept = UserDefaults.standard.string(forKey: "listOrder")
        return listOrders().first { "\($0)" == kept } ?? (UserDefaults.standard.bool(forKey: "byProject") ? .project : .state)
    }

    func reread() { Task { await read() } }

    func attachments(of thread: String) -> Attachments {
        if let kept = attached[thread] { return kept }
        let new = Attachments()
        attached[thread] = new
        return new
    }

    private nonisolated struct Asking: Equatable {
        let thread: String
        let visit: Int
        let unfolded: Set<UInt64>
        let noise: Noise
    }

    private func read() async {
        stale = true
        if let reading { return await reading.value }
        let work = Task {
            while stale {
                stale = false
                await build()
            }
            reading = nil
        }
        reading = work
        await work.value
    }

    private var wish: Asking? {
        current.map { Asking(thread: $0, visit: visit, unfolded: unfolded, noise: bare ? .all : Calls.now) }
    }

    private func build() async {
        guard let connection, let wish else { return }
        let turn = connection.threadTurn(id: wish.thread)
        if turn != nil, turn == conversation?.turn, wish == asked { return }
        let latest = turn == nil ? nil : await Self.conversation(wish, from: connection)
        guard wish == self.wish, self.connection === connection else {
            stale = true
            return
        }
        (conversation, asked) = (latest, wish)
        if !replies.isEmpty, let latest, latest.approval == nil {
            replies = replies.filter { !$0.key.hasPrefix("\(wish.thread)/") }
        }
    }

    @concurrent private nonisolated static func conversation(_ asking: Asking, from connection: Connection) async -> Conversation? {
        connection.thread(id: asking.thread, unfolded: Array(asking.unfolded), noise: asking.noise)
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
        await reach { try await $0.upload(name: name, contents: .bytes(bytes: bytes)) }
    }

    func upload(name: String, contents: Contents) async throws -> String {
        guard let connection else { throw Trouble.Offline(message: "Not connected") }
        return try await connection.upload(name: name, contents: contents)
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

    func find(_ goal: Goal) async -> String? {
        let (connection, visit) = (connection, visit)
        let here = { [self] in
            !Task.isCancelled && current == goal.thread && self.visit == visit && self.connection === connection
        }
        guard here() else { return nil }
        if let found = key(of: goal.item) { return found }
        bare = true
        await read()
        guard here() else { return nil }
        for case let .worked(id, _, false) in conversation?.rows ?? [] { unfolded.insert(id) }
        await read()
        return here() ? key(of: goal.item) : nil
    }

    private func key(of item: UInt64) -> String? {
        conversation?.rows.first { $0.key == "a\(item)" || $0.key == "u\(item)" }?.key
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
        await measure()
        keep()
    }

    func change(_ call: ThreadCall, in id: String) {
        guard let connection, changing.insert(id).inserted else { return }
        Task {
            defer { changing.remove(id) }
            guard self.connection === connection, await ask(.thread(call)) != nil,
                  self.connection === connection, current == id else { return }
            await read()
        }
    }

    func tell(_ command: Command) {
        Task { await ask(command) }
    }

    @discardableResult
    func open(_ id: String) async -> Bool {
        if current != id {
            leave()
            (current, unfolded, git, bare) = (id, [], nil, false)
            visit += 1
        }
        let command = Command.thread(.open(thread: id))
        let answer = link == .online ? await ask(command) : try? await attempt(command)
        await read()
        await refreshGit()
        return answer != nil
    }

    func leave() {
        if let current {
            connection?.close(thread: current)
            if goal?.thread == current { goal = nil }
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

    /// The agents that a stop left at work, each with the turn it is in.
    private func offered(_ thread: String) -> [String] {
        let turns = team(of: thread).offers.flatMap(\.args).filter { $0.key == "turns" }
        return turns.flatMap { $0.value.split(separator: " ").map(String.init) }
    }

    /// Whether agents still work after their thread was stopped, and nobody said yet what to do with them.
    func leftAtWork(_ thread: String) -> Bool {
        !offered(thread).allSatisfy(settled.contains)
    }

    func letWork(_ thread: String) {
        settled = Array((settled + offered(thread)).suffix(200))
        UserDefaults.standard.set(settled, forKey: "leftAtWork")
    }

    func toggle(_ row: UInt64) {
        if unfolded.remove(row) == nil {
            unfolded.insert(row)
        }
        reread()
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
        threadRepositories(thread: thread, projects: projects).map(\.name)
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
