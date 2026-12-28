import SwiftUI

struct Raised: ViewModifier {
    var round: CGFloat = 16
    var edge = Tone.border

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: round)
        content
            .background {
                shape
                    .fill(LinearGradient(colors: [Tone.lift, Tone.card], startPoint: .top, endPoint: .bottom))
                    .shadow(color: Tone.shade, radius: 9, y: 5)
            }
            .overlay { shape.strokeBorder(edge) }
    }
}

struct Sunk: ViewModifier {
    var round: CGFloat = 12

    func body(content: Content) -> some View {
        content.background(Tone.code.shadow(.inner(color: Tone.shade, radius: 2, y: 1)), in: .rect(cornerRadius: round))
    }
}

struct Graphite: ViewModifier {
    func body(content: Content) -> some View {
        content.scrollContentBackground(.hidden).background(Tone.bg)
    }
}

struct Solid: ButtonStyle {
    var bad = false
    var round = false
    @Environment(\.isEnabled) private var ready
    @Environment(\.controlSize) private var size

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(Tone.onPrimary)
            .padding(.horizontal, round ? 0 : size == .small ? 10 : 14)
            .padding(.vertical, round ? 0 : size == .small ? 5 : 7)
            .dynamicTypeSize(...(round ? DynamicTypeSize.xLarge : .accessibility5))
            .frame(width: round ? 34 : nil, height: round ? 34 : nil)
            .background(bad ? Tone.bad : Tone.primary, in: .capsule)
            .opacity(ready ? configuration.isPressed ? 0.75 : 1 : 0.4)
            .contentShape(.capsule)
    }
}
