import ShedFFI
import SwiftUI

/// What was said in a thread. The latest rows are all laid out, and earlier ones join when the reader comes near them.
/// A lazy stack only guesses the height of what it did not draw yet. In a long thread that is read from its end, the
/// guess could leave the screen without any row when the keyboard, a new message or an answer changed the height.
struct TalkView: View {
    let conversation: Conversation
    let reader: Reader
    @Environment(Model.self) private var model
    @State private var first: String?
    @State private var moved = false
    @State private var still = true
    @State private var spot = ScrollPosition()
    /// How far down the reader was when earlier rows joined, until those rows are laid out.
    @State private var held: CGFloat?
    /// Where the reader has to arrive after that. No more rows join before, or they would count from the old place.
    @State private var due: CGFloat?
    @State private var sight = Sight()
    @State private var atEnd = true
    @State private var searches = 0

    nonisolated private static let rows = "rows"
    private static let gap: CGFloat = 14
    private static let batch = 30
    private static let most = 120

    private var from: Int { from(conversation.rows) }

    private func from(_ rows: [Row]) -> Int {
        rows.firstIndex { $0.key == first } ?? max(0, rows.count - Self.batch)
    }

    var body: some View {
        let (from, asked, doing, last) = (from, conversation.asked, conversation.doing, conversation.rows.last?.key)
        let question = question
        ScrollViewReader { place in
            ScrollView {
                VStack(alignment: .leading, spacing: Self.gap) {
                    ForEach(conversation.rows[from...], id: \.key) { row in
                        said(row.key == question ? row.shortened : row, doing: row.key == last ? doing : nil)
                        if row.key == asked { clock(row.key) }
                    }
                    if let doing, conversation.rows.last?.holdsDoing != true {
                        StepLine(doing).accessibilityElement(children: .combine)
                    }
                }
                .padding(16)
                .coordinateSpace(.named(Self.rows))
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { was, now in
                    guard let held else { return }
                    let goal = held + now - was
                    (due, self.held) = (goal, nil)
                    if atEnd { spot.scrollTo(edge: .bottom) } else { spot.scrollTo(y: goal) }
                }
                .frame(maxWidth: 752)
                .frame(maxWidth: .infinity)
            }
            .scrollPosition($spot)
            .modifier(GoAlong(reader: reader, place: place))
            .onScrollPhaseChange { _, now, seen in
                still = now == .idle
                if !still { (moved, held, due) = (true, nil, nil) } else if moved { join(Near(seen.geometry, from: self.from, atEnd: atEnd)) }
            }
            .onScrollGeometryChange(for: Near?.self) { [ready = moved && still && searches == 0, atEnd] seen in
                ready ? Near(seen, from: from, atEnd: atEnd) : nil
            } action: { _, near in
                if still { join(near) }
            }
            .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.y + $0.contentInsets.top } action: { _, now in
                sight.above = now
                if let due, abs(now - due) < 60 { self.due = nil }
            }
            .onScrollGeometryChange(for: Int.self) { seen in
                Int(((seen.contentSize.height - seen.visibleRect.maxY) / 60).rounded(.down))
            } action: { _, steps in
                atEnd = steps < 1
            }
            .onChange(of: conversation.rows.map(\.key), initial: true) { before, now in begin(before, now) }
            .onChange(of: asked) { was, _ in stopped(was) }
            .task(id: Search(goal: model.goal, all: conversation.live)) { await go(to: model.goal, in: place) }
        }
        .defaultScrollAnchor(.bottom)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
        .scrollDismissesKeyboard(.interactively)
    }

    /// The line that holds the question of the open card, which says the same.
    private var question: String? {
        guard let approval = conversation.approval, approval.questions != nil else { return nil }
        guard model.replies[Reply.key(conversation.thread.id, approval)]?.hidden != true else { return nil }
        return conversation.rows.last { if case let .note(_, text) = $0 { approvalIsNote(approval: approval, text: text) } else { false } }?.key
    }

    private func said(_ row: Row, doing: Doing?) -> some View {
        RowView(row: row, cwd: conversation.thread.cwd, doing: row.holdsDoing ? doing : nil) { model.toggle($0) }.equatable()
            .onGeometryChange(for: Extent.self) { Extent($0.frame(in: .named(Self.rows))) } action: { was, now in grew(by: now.height - was.height, from: now.bottom - now.height + was.height) }
    }

    private func clock(_ message: String) -> some View {
        ClockRow(since: conversation.thread.status == .starting ? nil : conversation.thread.workingSince)
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.rows)) } action: { sight.clocks[message] = $0 }
    }

    /// The time under a message went without the row that takes its place, so what lies below moves up.
    private func stopped(_ message: String?) {
        guard let message, let clock = sight.clocks.removeValue(forKey: message) else { return }
        let rows = conversation.rows
        if let at = rows.firstIndex(where: { $0.key == message }), rows.indices.contains(at + 1), rows[at + 1].isWorked { return }
        grew(by: -clock.height - Self.gap, from: clock.maxY)
    }

    /// Keep the first row, or the nearest one after it when rows folded together. At the end only the latest rows stay.
    private func begin(_ before: [String], _ now: [String]) {
        let there = Set(now)
        let kept = first.flatMap { there.contains($0) ? $0 : nil } ?? before.drop { $0 != first }.first { there.contains($0) }
        var at = kept.flatMap { now.firstIndex(of: $0) } ?? max(0, now.count - Self.batch)
        if atEnd, still, searches == 0, now.count - at > Self.most { at = now.count - Self.most + Self.batch }
        first = now.indices.contains(at) ? now[at] : nil
    }

    private func start(at row: Int, of rows: [Row]) {
        let row = max(0, row)
        first = rows.indices.contains(row) ? rows[row].key : nil
    }

    /// Earlier rows join only while nothing moves, and the reader is put back by their height: the scroll view holds its
    /// place by itself only at the end. Under a finger it counts from where the drag began.
    private func join(_ near: Near?) {
        guard let near, near.from == from, searches == 0, held == nil, due.map({ abs(near.above - $0) < 60 }) ?? true else { return }
        (held, due) = (near.above, nil)
        start(at: near.from - Self.batch, of: conversation.rows)
    }

    /// A picture that loads above the reader would push down what they read. `end` is where the row ended before.
    private func grew(by more: CGFloat, from end: CGFloat) {
        let place = due ?? sight.above
        guard still, moved, !atEnd, held == nil, searches == 0, abs(more) >= 1, end < place else { return }
        let goal = place + more
        due = goal
        spot.scrollTo(y: goal)
    }

    /// How far down the reader is. Nothing is drawn again for it.
    private final class Sight {
        var above: CGFloat = 0
        /// Where the time under a message stands. For a moment there are two, when a second message joins the turn.
        var clocks: [String: CGRect] = [:]
    }

    /// The height of a row, and where it ends. Only the height counts as a change.
    private struct Extent: Equatable {
        let height: CGFloat
        let bottom: CGFloat

        nonisolated init(_ frame: CGRect) { (height, bottom) = (frame.height, frame.maxY) }
        nonisolated static func == (a: Self, b: Self) -> Bool { a.height == b.height }
    }

    /// The reader is near the first row laid out. SwiftUI leaves out a change that comes twice in one frame, so the place
    /// is part of it, as it is for the end: the next small move tells it again.
    private struct Near: Equatable {
        /// So many screens are ready above the reader, enough for a fling. At the end it is one, so what was left out there stays out.
        private static func ahead(_ atEnd: Bool) -> CGFloat { atEnd ? 1 : 4 }
        let from: Int
        let step: Int
        let above: CGFloat

        static func == (a: Self, b: Self) -> Bool { a.from == b.from && a.step == b.step }

        init?(_ seen: ScrollGeometry, from: Int, atEnd: Bool) {
            let above = seen.contentOffset.y + seen.contentInsets.top
            guard from > 0, above < seen.containerSize.height * Self.ahead(atEnd) else { return nil }
            (self.from, self.above, step) = (from, above, Int((above / 40).rounded(.down)))
        }
    }

    private struct Search: Equatable {
        let goal: Goal?
        let all: Bool
    }

    private func go(to goal: Goal?, in place: ScrollViewProxy) async {
        guard let goal, goal.thread == conversation.thread.id else { return }
        searches += 1
        defer { searches -= 1 }
        let all = conversation.live
        let key = await model.find(goal)
        guard !Task.isCancelled else { return }
        if let key {
            let rows = model.conversation?.rows ?? []
            let lost = !rows.contains { $0.key == first }
            if let at = rows.firstIndex(where: { $0.key == key }), lost || at < from(rows) { start(at: at - Self.batch, of: rows) }
            guard (try? await Task.sleep(for: .milliseconds(200))) != nil else { return }
            withAnimation { place.scrollTo(key, anchor: .top) }
            try? await Task.sleep(for: .milliseconds(600))
        }
        if key != nil || all, model.goal == goal { model.goal = nil }
    }
}
