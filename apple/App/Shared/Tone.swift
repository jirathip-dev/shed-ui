import SwiftUI
import UIKit

enum Tone {
    static let bg = pair(0xF6F5F4, 0x161616)
    static let card = pair(0xFFFFFF, 0x222222)
    static let message = pair(0xE9E8E6, 0x2A2A2A)
    static let code = pair(0xECEBE9, 0x1D1D1D)
    static let fg = pair(0x1B1B1B, 0xF2F2F2)
    static let muted = pair(0x5F5F5F, 0xA3A3A3)
    static let faint = pair(0x6B6B6B, 0x8E8E8E)
    static let border = pair(0x1B1B1B, 0xFFFFFF, 0.09)
    static let primary = pair(0x1B1B1B, 0xF4F4F4)
    static let ok = pair(0x2B7040, 0x8FD09B)
    static let need = pair(0x94580D, 0xF0B45C)
    static let bad = pair(0xB03A26, 0xF0937F)
    static let info = pair(0x1F5FB0, 0x8AB8F2)
    static let check = pair(0x0B6B6B, 0x6DD0C6)
    static let review = pair(0x6846B8, 0xB9A6F7)
    static let onPrimary = pair(0xFFFFFF, 0x171717)
    static let lift = pair(0xFFFFFF, 0x282828)
    static let shade = pair(0x3C2D1E, 0x000000, 0.16)
    static let blueKey = "blueChanges"
    private static var blue: Bool { UserDefaults.standard.bool(forKey: blueKey) }
    static var added: Color { blue ? pair(0x3B82F6, 0x3B82F6, 0.20) : pair(0x2B7040, 0x8FD09B, 0.13) }
    static var removed: Color { blue ? pair(0xF97316, 0xF97316, 0.17) : pair(0xB03A26, 0xF0937F, 0.12) }
    static var plus: Color { blue ? pair(0x1D4ED8, 0x60A5FA) : ok }
    static var minus: Color { blue ? pair(0xBE400C, 0xFB923C) : bad }
    static let keyword = pair(0x7C3AED, 0xC4B5FD)
    static let string = pair(0x15803D, 0x86EFAC)
    static let number = pair(0xBE400C, 0xFDBA74)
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
