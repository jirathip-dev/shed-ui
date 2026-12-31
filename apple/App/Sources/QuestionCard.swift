import ShedFFI
import SwiftUI

/// What was filled in for a card that waits, kept while the person looks elsewhere.
struct Reply {
    private(set) var id = UUID()
    var given: [Arg]? { didSet { id = UUID() } }
    var hidden = false

    static func key(_ thread: String, _ approval: Approval) -> String { "\(thread)/\(approval.id)/\(approval.asking)" }
}

/// How high the thread is above the keyboard, and how much of that the cards and the message box take.
struct Space: Equatable {
    var all: CGFloat = 0
    var taken: CGFloat = 0
}

/// What the agent waits for: a question, a permission, or one line while the person reads on.
struct WaitingCard: View {
    let thread: String
    let approval: Approval
    let space: Space
    let look: (String) -> Void
    @Environment(Model.self) private var model

    var body: some View {
        if model.replies[key]?.hidden == true {
            Button { model.replies[key]?.hidden = false } label: {
                HStack(spacing: 10) {
                    Label(approvalWaits(approval: approval), systemImage: "questionmark.circle")
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.up").foregroundStyle(Tone.muted).accessibilityHidden(true)
                }
                .font(.footnote.weight(.medium))
                .foregroundStyle(Tone.fg)
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .modifier(Pane(hue: Tone.need))
            .accessibilityHint("Shows it again")
        } else if let questions = approval.questions {
            QuestionCard(thread: thread, approval: approval, questions: questions, space: space, hide: hide).id(key)
        } else {
            ApprovalCard(thread: thread, approval: approval, hide: hide, look: look).id(key)
        }
    }

    private var key: String { Reply.key(thread, approval) }

    private func hide() {
        model.replies[key, default: Reply()].hidden = true
    }
}

struct QuestionCard: View {
    let thread: String
    let approval: Approval
    let questions: Questions
    let space: Space
    let hide: () -> Void
    @Environment(Model.self) private var model
    @State private var sent = false
    @State private var last: [Arg]?
    @State private var refusing = false
    @State private var shown: CGFloat = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if !questions.intro.isEmpty { Text(questions.intro).textSelection(.enabled) }
                    ForEach(questions.all, id: \.key) { query in
                        QueryView(query: query, note: queryNote(questions: questions, query: query), given: Binding { given } set: { model.replies[key, default: Reply()].given = $0 })
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollIndicatorsFlash(onAppear: true)
            .frame(maxHeight: most)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { shown = $0 }
            HStack(spacing: 10) {
                RoundButton(name: words.hide, glyph: "chevron.down", tint: Tone.fg, press: hide)
                Button(action: send) {
                    Text(words.send).font(.subheadline.weight(.medium)).lineLimit(1).minimumScaleFactor(0.5).frame(maxWidth: .infinity, minHeight: 30)
                }
                .buttonStyle(Solid())
                .disabled(!questionsReady(questions: questions, given: given))
                RoundButton(name: words.refuse, glyph: "xmark", tint: Tone.bad) { refusing = true }
            }
        }
        .disabled(sent)
        .padding(14)
        .modifier(Pane(hue: Tone.need))
        .alert(words.sure, isPresented: $refusing) {
            Button(words.refuse, role: .destructive, action: decline)
            Button(words.back, role: .cancel) {}
        }
    }

    private var words: CardText { cardText() }

    private var key: String { Reply.key(thread, approval) }

    private var most: CGFloat {
        let left = space.all - max(0, space.taken - shown) - 24
        return max(44, min(space.all * 0.6, left))
    }

    private var given: [Arg] {
        last ?? model.replies[key]?.given ?? questionsBegin(questions: questions)
    }

    private func send() {
        tell(.page(approvalReply(approval: approval, thread: thread, given: given)))
    }

    private func decline() {
        tell(.thread(.answer(thread: thread, approval: approval.id, asking: approval.asking, choice: "decline")))
    }

    private func tell(_ command: Command) {
        let answered = model.replies[key]?.id
        (sent, last) = (true, given)
        Task {
            if await model.ask(command) == nil {
                (sent, last) = (false, nil)
            } else if model.replies[key]?.id == answered {
                model.replies[key] = nil
            }
        }
    }
}

private struct QueryView: View {
    let query: Query
    let note: String
    @Binding var given: [Arg]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(query.text).textSelection(.enabled).accessibilityAddTraits(.isHeader)
            if !note.isEmpty { Text(note).font(.caption).foregroundStyle(Tone.muted) }
            ForEach(query.picks, id: \.id) { pick in row(pick) }
            if let own = queryWords(query: query) {
                TextField(queryHint(query: query), text: text(own), axis: .vertical)
                    .lineLimit(1 ... 6)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .modifier(Sunk())
                    .accessibilityLabel("Your own answer: \(query.text)")
                    .padding(.top, 4)
            }
        }
    }

    private func row(_ pick: Pick) -> some View {
        let on = queryPicked(query: query, given: given, id: pick.id)
        let glyph = query.several ? (on ? "checkmark.square.fill" : "square") : (on ? "checkmark.circle.fill" : "circle")
        return Button { given = queryTap(query: query, given: given, id: pick.id) } label: {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: glyph).foregroundStyle(on ? Tone.primary : Tone.muted).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(pick.name).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg)
                    if !pick.about.isEmpty { Text(pick.about).font(.footnote).foregroundStyle(Tone.muted) }
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .padding(.vertical, 6)
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func text(_ key: String) -> Binding<String> {
        Binding { filled(given: given, key: key) } set: { given = written(given: given, key: key, value: $0) }
    }
}

struct RoundButton: View {
    let name: String
    let glyph: String
    let tint: Color
    let press: () -> Void

    var body: some View {
        Button(action: press) {
            Label(name, systemImage: glyph)
                .labelStyle(.iconOnly)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(tint)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(width: 44, height: 44)
                .background(tint.opacity(0.12), in: .circle)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
    }
}
