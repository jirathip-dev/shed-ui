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

/// See-through glass for what floats over the conversation. It is solid when the person asks for less transparency or more contrast.
struct Pane: ViewModifier {
    var round: CGFloat = 16
    var hue: Color?
    /// Too faint to see, but enough to keep a tap from what lies behind.
    private static let touchable = 0.001
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: round)
        let ground = hue.map { Tone.card.mix(with: $0, by: 0.14) } ?? Tone.card
        let strong = contrast == .increased
        let solid = opaque || strong
        content
            .background(ground.opacity(solid ? 1 : Self.touchable), in: shape)
            .glassEffect(solid ? .identity : .regular.tint(hue?.opacity(0.14)), in: shape)
            .overlay { shape.strokeBorder(hue?.opacity(strong ? 1 : 0.45) ?? (strong ? Tone.muted : Tone.border)) }
    }
}

struct Sunk: ViewModifier {
    var round: CGFloat = 12

    func body(content: Content) -> some View {
        content.background(Tone.code.shadow(.inner(color: Tone.shade, radius: 2, y: 1)), in: .rect(cornerRadius: round))
    }
}

/// What scrolls gets soft and pale under the bar at the top, without a line.
struct Fading: ViewModifier {
    var edges: Edge.Set = .top

    func body(content: Content) -> some View {
        content.scrollEdgeEffectStyle(.soft, for: edges)
    }
}

/// The page's own colour, thin, over what lies behind the title. The system's fade alone leaves a ghost of the words between its two lines.
struct Veil: ViewModifier {
    func body(content: Content) -> some View {
        content.overlay(alignment: .top) {
            LinearGradient(
                stops: [.init(color: Tone.bg.opacity(0.65), location: 0), .init(color: Tone.bg.opacity(0.65), location: 0.8), .init(color: Tone.bg.opacity(0), location: 1)],
                startPoint: .top, endPoint: .bottom
            )
            .ignoresSafeArea(edges: .top)
            .frame(height: 0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

struct Graphite: ViewModifier {
    func body(content: Content) -> some View {
        content.scrollContentBackground(.hidden).background(Tone.bg).modifier(Fading())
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
