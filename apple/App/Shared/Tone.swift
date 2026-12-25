import SwiftUI
import UIKit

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
    static let blueKey = "blueChanges"
    private static var blue: Bool { UserDefaults.standard.bool(forKey: blueKey) }
    static var added: Color { blue ? pair(0x3B82F6, 0x3B82F6, 0.20) : pair(0x10B981, 0x10B981, 0.14) }
    static var removed: Color { blue ? pair(0xF97316, 0xF97316, 0.17) : pair(0xEF4444, 0xEF4444, 0.13) }
    static var plus: Color { blue ? pair(0x1D4ED8, 0x60A5FA) : ok }
    static var minus: Color { blue ? pair(0xC2410C, 0xFB923C) : bad }
    static let keyword = pair(0x7C3AED, 0xC4B5FD)
    static let string = pair(0x15803D, 0x86EFAC)
    static let number = pair(0xC2410C, 0xFDBA74)
    static let kind = pair(0x0369A1, 0x7DD3FC)
    static let series = [
        pair(0x3355D8, 0x5B7CFA), pair(0xEB6834, 0xD95926), pair(0x199E70, 0x199E70), pair(0x8E44AD, 0xB05FD0),
    ]

    static func rgb(_ hex: UInt32, _ alpha: Double = 1) -> UIColor {
        let part = { (shift: UInt32) in CGFloat((hex >> shift) & 0xFF) / 255 }
        return UIColor(red: part(16), green: part(8), blue: part(0), alpha: alpha)
    }

    private static func pair(_ light: UInt32, _ dark: UInt32, _ alpha: Double = 1) -> Color {
        let (day, night) = (rgb(light, alpha), rgb(dark, alpha))
        return Color(uiColor: UIColor { @Sendable in $0.userInterfaceStyle == .dark ? night : day })
    }
}
