import ShedFFI
import SwiftUI

struct MessageView: View {
    let text: String
    var id: UInt64?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(markdownBlocks(text: text).enumerated()), id: \.offset) { at, block in
                BlockView(block: block, place: "\(at)", message: id).id(id.map { "\($0)-\(at)" } ?? "\(at)")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contextMenu {
            Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
        }
    }
}

struct ReadText: View {
    let spans: [Span]
    let place: String
    let message: UInt64?
    @Environment(Reader.self) private var reader: Reader?

    var body: some View {
        let reading = message != nil && reader?.item == message
        Text(styled(spans, mark: reading ? reader?.mark(message, place) : nil))
            .gesture(TapGesture().onEnded { reader?.go(from: place) }, isEnabled: reading)
    }
}

struct BlockView: View {
    let block: ShedFFI.Block
    let place: String
    let message: UInt64?

    var body: some View {
        switch block {
        case let .heading(level, spans):
            read(spans, place).font(level <= 1 ? .title3.bold() : level == 2 ? .headline : .subheadline.bold())
        case let .text(spans, quote):
            read(spans, place)
                .textSelection(.enabled)
                .foregroundStyle(quote ? Tone.muted : Tone.fg)
                .padding(.leading, quote ? 12 : 0)
                .overlay(alignment: .leading) {
                    if quote { Capsule().fill(Tone.border).frame(width: 3) }
                }
        case let .item(depth, marker, spans):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(marker).foregroundStyle(Tone.faint)
                read(spans, place).textSelection(.enabled)
            }
            .padding(.leading, CGFloat(depth) * 18)
        case let .code(language, text):
            CodeView(name: language, code: text, copies: true)
        case let .table(head, rows):
            ScrollView(.horizontal) {
                Grid(alignment: .topLeading, horizontalSpacing: 18, verticalSpacing: 8) {
                    GridRow { cells(head, 0).bold() }
                    ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                        Divider()
                        GridRow { cells(row, at + 1) }
                    }
                }
                .font(.footnote)
                .padding(12)
            }
            .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
        case let .formula(tex): FormulaView(tex: tex)
        case let .picture(path, name): ShownPicture(path: path, name: name)
        case .rule:
            Divider()
        }
    }

    private func read(_ spans: [Span], _ place: String) -> ReadText {
        ReadText(spans: spans, place: place, message: message)
    }

    private func cells(_ row: [[Span]], _ number: Int) -> some View {
        ForEach(Array(row.enumerated()), id: \.offset) { at, spans in
            read(spans, "\(place)-\(number)-\(at)").frame(maxWidth: 220, alignment: .leading).fixedSize(horizontal: false, vertical: true)
        }
    }
}

func leading(_ link: String?) -> URL? {
    link.flatMap(URL.init(string:)).flatMap { ["https", "http", "shed-ui"].contains($0.scheme) ? $0 : nil }
}

func named(_ prompt: String) -> AttributedString {
    said(text: prompt).reduce(into: AttributedString()) { out, piece in
        var text = AttributedString(piece.text)
        text.link = leading(piece.link)
        out += text
    }
}

func styled(_ spans: [Span], mark: Uttered? = nil) -> AttributedString {
    var out = AttributedString()
    for span in spans {
        var piece = AttributedString(span.text)
        var intent: InlinePresentationIntent = []
        if span.bold { intent.insert(.stronglyEmphasized) }
        if span.italic { intent.insert(.emphasized) }
        if span.strike { intent.insert(.strikethrough) }
        if span.code { intent.insert(.code) }
        piece.inlinePresentationIntent = intent
        if span.code { piece.backgroundColor = Tone.message }
        piece.link = leading(spanLink(span: span))
        out += piece
    }
    if let mark, let range = Range(NSRange(Int(mark.start)..<Int(mark.end)), in: out) {
        out[range].backgroundColor = Tone.primary.opacity(0.35)
    }
    return out
}

func coloured(_ line: [Piece]) -> AttributedString {
    line.reduce(into: AttributedString()) { out, piece in
        var text = AttributedString(piece.text)
        text.foregroundColor = Tone.token(piece.token)
        out += text
    }
}

struct CodeView: View {
    let name: String
    let code: String
    var copies = false

    var body: some View {
        let lines = codeLines(name: name, code: code).map(coloured)
        let all = lines.enumerated().reduce(into: AttributedString()) { out, line in
            if line.offset > 0 { out += AttributedString("\n") }
            out += line.element
        }
        VStack(alignment: .leading, spacing: 0) {
            if copies {
                HStack {
                    Text(name.isEmpty ? "text" : name).foregroundStyle(Tone.faint)
                    Spacer()
                    Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = code }
                        .labelStyle(Reachable())
                        .padding(-10)
                }
                .font(.caption)
                .padding(.horizontal, 12)
                .padding(.top, 8)
            }
            ScrollView(.horizontal) {
                Text(all).font(.caption.monospaced()).textSelection(.enabled).padding(12)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Tone.code, in: .rect(cornerRadius: 10))
        .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
    }
}

struct CodeWidth: ViewModifier {
    let longest: Int
    @ScaledMetric(relativeTo: .caption) private var cell = 7.4

    func body(content: Content) -> some View {
        let wanted = Double(longest) * cell + 80
        content.containerRelativeFrame(.horizontal, alignment: .leading) { width, _ in max(width, wanted) }
    }
}

struct DiffLines: View {
    let path: String
    let lines: [Line]
    var saying = "Ask about this line"
    var ask: ((Line) -> Void)?
    @State private var limit = Self.step

    private static let step = 500

    var body: some View {
        let shown = lines.prefix(limit)
        VStack(alignment: .leading, spacing: 8) {
            table(shown)
            if shown.count < lines.count {
                Button("Show more lines (\(lines.count - shown.count) left)") { limit += Self.step }.font(.footnote)
            }
        }
    }

    private func table(_ shown: ArraySlice<Line>) -> some View {
        ScrollView(.horizontal) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(shown.enumerated()), id: \.offset) { _, line in
                    HStack(alignment: .top, spacing: 8) {
                        Text(line.new.map(String.init) ?? line.old.map(String.init) ?? "")
                            .foregroundStyle(Tone.faint)
                            .frame(width: 34, alignment: .trailing)
                        Text(sign(line.kind)).foregroundStyle(Tone.faint)
                        if line.kind == .hunk {
                            Text(line.text).foregroundStyle(Tone.faint)
                        } else {
                            Text(coloured(codeLines(name: path, code: line.text).first ?? []))
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.vertical, 1)
                    .padding(.trailing, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contextMenu {
                        Button("Copy line", systemImage: "doc.on.doc") { UIPasteboard.general.string = line.text }
                        if let ask, line.kind != .hunk {
                            Button(saying, systemImage: "text.bubble") { ask(line) }
                        }
                    }
                    .background(line.kind == .added ? Tone.added : line.kind == .removed ? Tone.removed : .clear)
                }
            }
            .modifier(CodeWidth(longest: shown.map(\.text.count).max() ?? 0))
        }
        .font(.caption.monospaced())
        .background(Tone.code, in: .rect(cornerRadius: 10))
        .clipShape(.rect(cornerRadius: 10))
        .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
    }

    private func sign(_ kind: Kind) -> String {
        switch kind {
        case .added: "+"
        case .removed: "-"
        case .same, .hunk: " "
        }
    }
}
