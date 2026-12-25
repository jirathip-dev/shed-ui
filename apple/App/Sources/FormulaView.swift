import ShedFFI
import SwiftUI

struct FormulaView: View {
    let tex: String

    var body: some View {
        ScrollView(.horizontal) {
            MathRow(items: formulaParts(tex: tex), size: 19)
                .padding(.vertical, 6)
                .containerRelativeFrame(.horizontal, alignment: .center) { room, _ in max(0, room - 32) }
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tex)
        .contextMenu {
            Button("Copy formula", systemImage: "doc.on.doc") { UIPasteboard.general.string = tex }
        }
    }
}

private struct MathRow: View {
    let items: [Math]
    let size: CGFloat
    var tight = false

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in MathPart(part: item, size: size, tight: tight) }
        }
        .fixedSize()
    }
}

private struct MathPart: View {
    let part: Math
    let size: CGFloat
    let tight: Bool

    private var small: CGFloat { max(9, size * 0.7) }

    var body: some View {
        switch part {
        case let .symbol(text, sign): symbol(text, sign)
        case let .space(width): Color.clear.frame(width: size * CGFloat(width) / 18, height: 1)
        case let .row(items): MathRow(items: items, size: size, tight: tight)
        case let .fraction(over, under, bar): fraction(over, under, bar)
        case let .root(index, body): root(index, body)
        case let .script(base, up, under): script(base, up, under)
        case let .stack(base, over, under): stack(base, over, under)
        case let .accent(mark, body):
            MathRow(items: body, size: size, tight: tight).overlay(alignment: .top) { glyph(mark, 1).offset(y: size * -0.2) }
        case let .fence(open, body, close):
            HStack(spacing: 0) {
                glyph(open, tall(body) > 1 ? tall(body) * 1.15 : 1)
                MathRow(items: body, size: size, tight: tight)
                glyph(close, tall(body) > 1 ? tall(body) * 1.15 : 1)
            }
        case let .grid(rows, equations): grid(rows, equations)
        }
    }

    private func tall(_ items: [Math]) -> CGFloat { CGFloat(formulaLines(items: items)) }

    private func glyph(_ text: String, _ tall: CGFloat) -> Text {
        Text(verbatim: text).font(.system(size: size * tall, design: .serif))
    }

    @ViewBuilder private func symbol(_ text: String, _ sign: Sign) -> some View {
        switch sign {
        case .letter: glyph(text, 1).italic()
        case .plain, .under: glyph(text, 1)
        case .name: glyph(text, 1).padding(.trailing, size * 0.17)
        case .between: glyph(text, 1).padding(.horizontal, tight ? 0 : size * 0.24)
        case .comma: glyph(text, 1).padding(.trailing, size * 0.2)
        case .large: glyph(text, 1.6).padding(.horizontal, size * 0.08)
        }
    }

    private func fraction(_ over: [Math], _ under: [Math], _ bar: Bool) -> some View {
        VStack(spacing: 1) {
            MathRow(items: over, size: size, tight: tight).padding(.horizontal, 3)
            Rectangle().fill(bar ? Tone.fg : .clear).frame(height: 1)
            MathRow(items: under, size: size, tight: tight).padding(.horizontal, 3)
        }
        .fixedSize()
        .padding(.horizontal, size * 0.12)
    }

    private func root(_ index: [Math], _ body: [Math]) -> some View {
        HStack(spacing: 0) {
            if !index.isEmpty {
                MathRow(items: index, size: small * 0.7, tight: true)
                    .padding(.bottom, size * tall(body) * 0.6)
                    .padding(.trailing, size * -0.25)
            }
            glyph("√", tall(body) * 1.2).offset(y: size * tall(body) * -0.03)
            MathRow(items: body, size: size, tight: tight)
                .padding(.horizontal, 2)
                .padding(.top, 1)
                .overlay(alignment: .top) { Rectangle().fill(Tone.fg).frame(height: 1) }
        }
    }

    private func script(_ base: [Math], _ up: [Math], _ under: [Math]) -> some View {
        let away = size * (tall(base) * 1.3 - 0.45)
        let both = !up.isEmpty && !under.isEmpty
        return HStack(spacing: 1) {
            MathRow(items: base, size: size, tight: tight)
            VStack(alignment: .leading, spacing: both ? max(0, away - small * 1.3) : 0) {
                if !up.isEmpty { MathRow(items: up, size: small, tight: true) }
                if !under.isEmpty { MathRow(items: under, size: small, tight: true) }
            }
            .padding(under.isEmpty ? .bottom : .top, both ? 0 : away)
        }
    }

    private func stack(_ base: [Math], _ over: [Math], _ under: [Math]) -> some View {
        VStack(spacing: 0) {
            MathRow(items: over, size: small, tight: true).frame(minHeight: small * 1.3)
            MathRow(items: base, size: size, tight: tight)
            MathRow(items: under, size: small, tight: true).frame(minHeight: small * 1.3)
        }
        .padding(.horizontal, 2)
    }

    private func grid(_ rows: [[[Math]]], _ equations: Bool) -> some View {
        Grid(horizontalSpacing: size * (equations ? 0.1 : 0.9), verticalSpacing: size * 0.3) {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, cells in
                GridRow {
                    ForEach(Array(cells.enumerated()), id: \.offset) { at, cell in
                        MathRow(items: cell, size: size, tight: tight)
                            .gridColumnAlignment(equations ? (at.isMultiple(of: 2) ? .trailing : .leading) : .center)
                    }
                }
            }
        }
    }
}
