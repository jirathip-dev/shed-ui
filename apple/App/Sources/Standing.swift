import ShedFFI
import SwiftUI

extension Stand {
    var symbol: String {
        switch self {
        case .needsYou: "exclamationmark.circle"
        case .failed: "xmark.circle"
        case .starting, .working: "circle.dotted"
        case .reading: "book"
        case .writing: "chevron.left.forwardslash.chevron.right"
        case .testing: "checklist"
        case .reviewing: "eye"
        case .done: "checkmark.circle"
        case .stopped: "stop.circle"
        }
    }

    var color: Color {
        switch self {
        case .needsYou: Tone.need
        case .failed: Tone.bad
        case .starting, .working, .reading, .writing: Tone.info
        case .testing: Tone.check
        case .reviewing: Tone.review
        case .done: Tone.ok
        case .stopped: Tone.muted
        }
    }
}

struct Age: View {
    let then: UInt64

    var body: some View {
        TimelineView(.periodic(from: .now, by: 20)) { _ in Text(ago(now: now(), then: then)).monospacedDigit() }
    }
}

struct StatusLabel: View {
    let thread: Thread
    var short = false

    var body: some View {
        let standing = threadStand(thread: thread)
        switch thread.status {
        case .idle where standing.stand == .done: quiet
        case .approval, .failed, .idle: Label(standing.word, systemImage: standing.stand.symbol).foregroundStyle(standing.stand.color)
        case .starting, .working:
            ViewThatFits(in: .horizontal) {
                if !short { busy(standing, word: standing.word) }
                busy(standing, word: "")
            }
            .foregroundStyle(standing.stand.color)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(standing.word), \(ago(now: now(), then: standing.since))")
        }
    }

    private func busy(_ standing: ShedFFI.Standing, word: String) -> some View {
        HStack(spacing: 4) {
            Image(systemName: standing.stand.symbol).imageScale(.small)
            if !word.isEmpty { Text(word) }
            Age(then: standing.since)
        }
        .fixedSize()
    }

    @ViewBuilder private var quiet: some View {
        if thread.limit != nil {
            Text("Limited").foregroundStyle(Tone.muted)
        } else if thread.unread {
            Label("Done", systemImage: "checkmark").foregroundStyle(Tone.ok)
        } else if thread.watched {
            Label("Watching", systemImage: "eye").foregroundStyle(Tone.info)
        } else {
            Age(then: thread.updated).foregroundStyle(Tone.faint)
        }
    }
}

private struct Tight: LabelStyle {
    var short = false

    @ViewBuilder func makeBody(configuration: Configuration) -> some View {
        if short {
            configuration.icon.accessibilityLabel { _ in configuration.title }
        } else {
            HStack(spacing: 5) {
                configuration.icon
                configuration.title
            }
        }
    }
}

/// An agent's own icon, for light and for dark ground.
struct Face {
    let day: UIImage
    let night: UIImage

    init?(_ icon: Emblem?) {
        guard let icon, let data = Data(base64Encoded: icon.day), let day = UIImage(data: data) else { return nil }
        self.day = day
        night = icon.night.flatMap { Data(base64Encoded: $0) }.flatMap(UIImage.init(data:)) ?? day
    }

    static func all(_ agents: [Agent]) -> [String: Face] {
        Dictionary(agents.compactMap { agent in Face(agent.icon).map { (agent.id, $0) } }) { $1 }
    }
}

struct AgentMark: View {
    let agent: String
    var size: CGFloat = 18

    @Environment(Model.self) private var model: Model?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Group {
            if let face = model?.faces[agent] {
                Image(uiImage: scheme == .dark ? face.night : face.day)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: size * 0.64, height: size * 0.64)
            } else if agent.contains("claude") {
                Image(systemName: "sparkle")
            } else if agent.contains("codex") {
                Image(systemName: "hexagon")
            } else {
                Text(agentName(id: agent).prefix(1))
            }
        }
        .font(.system(size: size / 2, weight: .semibold))
        .foregroundStyle(Tone.fg)
        .frame(width: size, height: size)
        .background(Tone.message, in: .circle)
        .overlay { Circle().strokeBorder(Tone.card, lineWidth: 1.5) }
    }
}

struct Crew: View {
    let thread: Thread
    var most = 3

    var body: some View {
        let hands = threadMarks(thread: thread)
        HStack(spacing: -5) {
            ForEach(Array(hands.suffix(most).enumerated()), id: \.offset) { at, hand in
                AgentMark(agent: hand.agent).zIndex(Double(at))
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([threadHands(thread: thread), threadHelped(thread: thread)].compactMap(\.self).joined(separator: ". "))
    }
}

struct PullMark: View {
    let thread: Thread

    var body: some View {
        if let pulls = threadPulled(thread: thread) {
            HStack(spacing: 3) {
                Image(systemName: "arrow.triangle.pull").imageScale(.small)
                Text(pulls.text).monospacedDigit()
            }
            .fixedSize()
            .foregroundStyle(pullColor(pulls.state))
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(pulls.count == 1 ? "Pull request \(pulls.text), \(pulls.state ?? "")" : "\(pulls.count) pull requests")
        }
    }
}

struct ThreadRow: View {
    let thread: Thread
    let repos: [String]
    var group: String?
    @Environment(\.dynamicTypeSize) private var size

    private var place: String { repos.first ?? "" }

    private var words: String {
        let more = repos.count - 1
        let also = more > 1 ? "\(place) +\(more)" : more == 1 ? "\(place), also \(repos[1])" : place
        return [thread.elsewhere?.name, group, also].compactMap(\.self).joined(separator: " · ")
    }

    var body: some View {
        HStack(spacing: 10) {
            Badge(name: place, size: 28)
            VStack(alignment: .leading, spacing: 3) {
                ViewThatFits(in: .horizontal) {
                    head(short: false).lineLimit(1)
                    head(short: true)
                }
                ViewThatFits(in: .horizontal) {
                    line(branch: true)
                    line(branch: false)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(words)
                        marks
                    }
                }
                .foregroundStyle(Tone.muted)
                if let reason = threadReason(thread: thread, now: now()) {
                    Text(reason).foregroundStyle(Tone.fg.opacity(0.86)).lineLimit(size.isAccessibilitySize ? 4 : 2)
                }
            }
            .font(.caption)
        }
        .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] + 38 }
        .alignmentGuide(.listRowSeparatorTrailing) { $0[.trailing] }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private func head(short: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(thread.title).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg)
            if thread.control { Image(systemName: "binoculars.fill").imageScale(.small).foregroundStyle(Tone.info).accessibilityLabel(controlName()) }
            if thread.pinned { Image(systemName: "pin.fill").imageScale(.small).foregroundStyle(Tone.faint).accessibilityLabel("Pinned") }
            Spacer(minLength: 6)
            Group {
                if let since = thread.elsewhere?.asleep {
                    Label("Asleep since \(clock(since))", systemImage: "moon.zzz").foregroundStyle(Tone.muted)
                } else {
                    StatusLabel(thread: thread, short: short)
                }
            }
            .labelStyle(Tight(short: short)).font(.caption.weight(.medium)).fixedSize()
        }
    }

    private func line(branch: Bool) -> some View {
        HStack(spacing: 6) {
            Text([words, branch ? thread.branch : nil].compactMap(\.self).joined(separator: " · ")).lineLimit(1).fixedSize()
            Spacer(minLength: 6)
            marks
        }
    }

    private var marks: some View {
        HStack(spacing: 6) {
            PullMark(thread: thread).fontWeight(.medium)
            Crew(thread: thread)
        }
    }
}

struct ThreadDetails: View {
    let thread: Thread
    let repos: [String]
    let machine: String

    var body: some View {
        let standing = threadStand(thread: thread)
        let hands = threadCrew(thread: thread)
        VStack(alignment: .leading, spacing: 13) {
            Text(thread.title).font(.headline)
            line("desktopcomputer", "\(repos.first ?? "") on \(thread.moved?.name ?? machine)",
                [repos.count > 1 ? "also \(repos.dropFirst().joined(separator: ", "))" : nil, thread.branch, thread.worktree ? "own copy" : nil])
            line(standing.stand.symbol, threadGoes(thread: thread, now: now()), [thread.error], color: standing.stand.color)
            line(
                "arrow.left.arrow.right", hands.count > 1 ? "\(hands.count) agents worked here" : "One agent worked here", [threadHands(thread: thread)]
            )
            if let helped = threadHelped(thread: thread) { line("person.2", helped, []) }
            let pulls = threadPulls(thread: thread)
            ForEach(pulls.prefix(6), id: \.link) { pull in
                line("arrow.triangle.pull", "\(pull.name) \(pull.title)", [pull.state?.capitalized], color: pullColor(pull.state))
            }
            if pulls.count > 6 { Text("and \(pulls.count - 6) more\(thread.elsewhere == nil ? ", in the menu" : "")").font(.caption).foregroundStyle(Tone.muted).padding(.leading, 31) }
        }
        .padding(18)
        .frame(width: 330, alignment: .leading)
        .background(Tone.card)
    }

    private func line(_ symbol: String, _ title: String, _ about: [String?], color: Color = Tone.muted) -> some View {
        let words = about.compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " · ")
        return HStack(alignment: .firstTextBaseline, spacing: 11) {
            Image(systemName: symbol).foregroundStyle(color).frame(width: 20)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.weight(.medium)).lineLimit(2)
                if !words.isEmpty { Text(words).font(.caption).foregroundStyle(Tone.muted).lineLimit(2) }
            }
        }
        .foregroundStyle(Tone.fg)
    }
}
