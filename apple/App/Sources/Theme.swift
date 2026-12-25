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
        let hue = Double(ShedFFI.tint(name: name, count: 360)) / 360
        let dark = scheme == .dark
        Text(monogram(name: name))
            .font(.system(size: size * 0.48, weight: .bold))
            .foregroundStyle(Color(hue: hue, saturation: dark ? 0.35 : 0.85, brightness: dark ? 0.95 : 0.5))
            .frame(width: size, height: size)
            .background(Color(hue: hue, saturation: 0.7, brightness: 0.8).opacity(0.2), in: .rect(cornerRadius: size * 0.28))
            .accessibilityHidden(true)
    }
}

nonisolated struct Mark: Shape {
    func path(in rect: CGRect) -> Path {
        let at = { (x: CGFloat, y: CGFloat) in
            CGPoint(x: rect.minX + x / 24 * rect.width, y: rect.minY + y / 24 * rect.height)
        }
        var path = Path()
        path.addLines([at(3, 11), at(12, 4), at(21, 11)])
        path.addLines([at(5.5, 9.5), at(5.5, 20), at(18.5, 20), at(18.5, 9.5)])
        path.addLines([at(9, 20), at(9, 14), at(15, 14), at(15, 20)])
        return path.strokedPath(StrokeStyle(lineWidth: rect.width / 14, lineCap: .round, lineJoin: .round))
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
