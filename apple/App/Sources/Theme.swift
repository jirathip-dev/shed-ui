import ShedFFI
import SwiftUI

enum Tone {
    static let bg = pair(0xFFFFFF, 0x0A0A0B)
    static let card = pair(0xFFFFFF, 0x141416)
    static let message = pair(0xEEEEF1, 0x1F1F23)
    static let code = pair(0xF7F7F8, 0x121214)
    static let fg = pair(0x18181B, 0xF4F4F5)
    static let muted = pair(0x63636C, 0xA1A1AA)
    static let faint = pair(0x85858F, 0x71717A)
    static let border = pair(0x18181B, 0xFFFFFF, 0.10)
    static let primary = pair(0x3355D8, 0x5B7CFA)
    static let ok = pair(0x047857, 0x34D399)
    static let warn = pair(0xB45309, 0xFBBF24)
    static let bad = pair(0xC81E1E, 0xF87171)
    static let info = pair(0x1D4ED8, 0x60A5FA)
    static let added = pair(0x10B981, 0x10B981, 0.14)
    static let removed = pair(0xEF4444, 0xEF4444, 0.13)
    static let keyword = pair(0x7C3AED, 0xC4B5FD)
    static let string = pair(0x15803D, 0x86EFAC)
    static let number = pair(0xC2410C, 0xFDBA74)
    static let kind = pair(0x0369A1, 0x7DD3FC)

    static func rgb(_ hex: UInt32, _ alpha: Double = 1) -> UIColor {
        let part = { (shift: UInt32) in CGFloat((hex >> shift) & 0xFF) / 255 }
        return UIColor(red: part(16), green: part(8), blue: part(0), alpha: alpha)
    }

    private static func pair(_ light: UInt32, _ dark: UInt32, _ alpha: Double = 1) -> Color {
        let (day, night) = (rgb(light, alpha), rgb(dark, alpha))
        return Color(uiColor: UIColor { @Sendable in $0.userInterfaceStyle == .dark ? night : day })
    }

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
