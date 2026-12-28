import ShedFFI
import SwiftUI

extension Tone {
    static func token(_ token: Token) -> Color {
        switch token {
        case .plain: fg
        case .keyword: keyword
        case .text: string
        case .comment: faint
        case .number: number
        case .type: kind
        }
    }
}

enum Look: String, CaseIterable {
    case system, light, dark

    var scheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

struct Badge: View {
    let name: String
    var size: CGFloat = 18
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let hue = Double(ShedFFI.tint(name: name, count: repositoryTints())) / Double(repositoryTints())
        let dark = scheme == .dark
        let none = name.isEmpty || name == "No project"
        Group {
            if none { Image(systemName: "bubble.left.fill").imageScale(.small) } else { Text(monogram(name: name)) }
        }
        .font(.system(size: size * 0.48, weight: .bold))
        .foregroundStyle(none ? Tone.muted : Color(hue: hue, saturation: dark ? 0.35 : 0.85, brightness: dark ? 0.95 : 0.5))
        .frame(width: size, height: size)
        .background(none ? Tone.message : Color(hue: hue, saturation: 0.7, brightness: 0.8).opacity(0.2), in: .rect(cornerRadius: size * 0.28))
        .accessibilityHidden(true)
    }
}

func now() -> UInt64 {
    UInt64(max(0, Date.now.timeIntervalSince1970))
}

struct Reachable: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        Label(configuration).labelStyle(.iconOnly).frame(minWidth: 36, minHeight: 36).contentShape(.rect)
    }
}
