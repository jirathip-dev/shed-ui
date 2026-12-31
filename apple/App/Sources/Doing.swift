import ShedFFI
import SwiftUI

/// What the agent does right now, for the last line of the conversation.
nonisolated struct Doing: Equatable {
    let icon: String
    let text: String
    let glows: Bool
}

extension Conversation {
    private var busy: Bool { [.starting, .working, .approval].contains(thread.status) }

    /// The message the agent works on. Under it stands how long, until the row that says how long it took is there.
    var asked: String? {
        guard busy, let at = rows.lastIndex(where: \.isUser), !rows[at...].contains(where: \.isWorked) else { return nil }
        return rows[at].key
    }

    var doing: Doing? {
        guard busy else { return nil }
        // a message or an answer can stand below a step that still runs
        let step = rows.reversed().lazy.compactMap(\.running).first
        if thread.status == .approval {
            return Doing(icon: step.map { ToolView.symbol($0.kind) } ?? "hand.raised", text: step?.name(in: thread.cwd) ?? "Waiting for you", glows: false)
        }
        if let step { return Doing(icon: ToolView.symbol(step.kind), text: step.name(in: thread.cwd), glows: true) }
        if thread.status == .starting { return Doing(icon: "hourglass", text: "Starting the agent", glows: true) }
        // with the steps left out by a setting nobody can tell whether one runs
        let told = [.all, .failed].contains(Calls.now)
        return Doing(icon: told ? "brain" : "sparkle", text: told ? "Thinking" : "Working", glows: true)
    }
}

extension Row {
    fileprivate var isUser: Bool { if case .user = self { true } else { false } }
    var isWorked: Bool { if case .worked = self { true } else { false } }

    /// What the agent does shows in the row of its steps, or where the buttons of its answer will stand.
    var holdsDoing: Bool {
        switch self {
        case .tools, .assistant: true
        default: false
        }
    }

    fileprivate var running: Tool? {
        guard case let .tools(_, _, tools, _, true) = self else { return nil }
        return tools.last { !toolEnded(tool: $0) }
    }
}

extension Tool {
    func name(in cwd: String) -> String { title.isEmpty ? kind : title.replacing("\(cwd)/", with: "") }
}

/// One line with a small picture for a step of the agent. While it runs, light moves through it.
struct StepLine: View {
    let icon: String
    let text: String
    var glows = false
    /// Whether what is behind the line shows. Without it the line does not open.
    var open: Bool?
    var failed = false
    @ScaledMetric(relativeTo: .footnote) private var side = 19.0

    var body: some View {
        HStack(spacing: 5) {
            words(icon: Tone.faint, text: Tone.muted)
                .overlay { if glows { Glow { words(icon: Tone.fg, text: Tone.fg) } } }
            if let open {
                Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small).foregroundStyle(Tone.muted)
            }
            if failed { Text("failed").foregroundStyle(Tone.bad) }
        }
        .font(.footnote)
        .contentShape(.rect)
    }

    private func words(icon tint: Color, text shade: Color) -> some View {
        HStack(spacing: 7) {
            Image(systemName: icon).frame(width: side, height: side * 0.85).foregroundStyle(tint).accessibilityHidden(true)
            ZStack(alignment: .leading) {
                // words that are made smaller to fit keep the height of a line
                Text(verbatim: " ").hidden()
                Text(text).lineLimit(1).minimumScaleFactor(open == nil ? 0.7 : 1).foregroundStyle(shade)
            }
        }
    }
}

extension StepLine {
    init(_ doing: Doing) { self.init(icon: doing.icon, text: doing.text, glows: doing.glows) }
}

/// A band of light that moves over what lies below, then rests. The bright copy shows only where the band is.
struct Glow<Bright: View>: View {
    @ViewBuilder let bright: Bright
    @Environment(\.accessibilityReduceMotion) private var calm
    @Environment(\.scenePhase) private var phase

    private static var band: CGFloat { 72 }

    var body: some View {
        if !calm, phase == .active {
            TimelineView(Sweep()) { moment in
                bright.mask {
                    GeometryReader { room in
                        LinearGradient(colors: [0, 0.12, 0.55, 1, 0.55, 0.12, 0].map(Color.black.opacity), startPoint: .leading, endPoint: .trailing)
                            .frame(width: Self.band)
                            .offset(x: (room.size.width + Self.band) * Sweep.share(at: moment.date) - Self.band)
                    }
                }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

/// When the band moves: a few steps over the text, then nothing is drawn until the next round. All lines keep the same time.
struct Sweep: TimelineSchedule {
    private static let steps = 12
    private static let step = 1.35 / Double(steps)
    private static let round = 1.35 + 1.45

    static func share(at date: Date) -> Double {
        let into = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: round)
        return min(1, (into / step).rounded() / Double(steps))
    }

    func entries(from start: Date, mode _: TimelineScheduleMode) -> some Sequence<Date> {
        let first = (start.timeIntervalSinceReferenceDate / Self.round).rounded(.down) * Self.round
        return (0...).lazy.map { at in
            let (rounds, steps) = at.quotientAndRemainder(dividingBy: Self.steps + 1)
            return Date(timeIntervalSinceReferenceDate: first + Double(rounds) * Self.round + Double(steps) * Self.step)
        }
    }
}

/// How long the agent works on a message, as high as the row that takes its place when it is done.
struct ClockRow: View {
    /// Without it the agent is still starting. The service counts from when it began, so a time before that would jump back.
    let since: UInt64?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TimelineView(.periodic(from: .now, by: 1)) { _ in
                Text(since.map { "Working for \(Elapsed.since($0))" } ?? "Working").monospacedDigit().lineLimit(1)
            }
            .font(.footnote)
            .foregroundStyle(Tone.muted)
            .accessibilityAddTraits(.updatesFrequently)
            Divider()
        }
    }
}
