import ApplicationServices
import Foundation

struct Words {
    private static let most = 20000
    private static let deepest = 40
    private let until = Date.now.addingTimeInterval(1.5)
    private var left = 3000
    private var long = 0
    private var lines: [String] = []

    static func of(_ window: Seen) -> String? {
        guard AXIsProcessTrusted() else { return nil }
        let app = AXUIElementCreateApplication(window.pid)
        AXUIElementSetMessagingTimeout(app, 0.5)
        let all: [AXUIElement] = value(app, kAXWindowsAttribute) ?? []
        guard let root = all.first(where: { value($0, kAXTitleAttribute) == window.title }) ?? all.first else { return nil }
        var words = Words()
        words.read(root, 0)
        return words.lines.isEmpty ? nil : words.lines.joined(separator: "\n")
    }

    private static func value<T>(_ element: AXUIElement, _ name: String) -> T? {
        var found: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &found) == .success else { return nil }
        return found as? T
    }

    private mutating func read(_ element: AXUIElement, _ depth: Int) {
        guard left > 0, long < Self.most, depth < Self.deepest, Date.now < until else { return }
        left -= 1
        let role: String = Self.value(element, kAXRoleAttribute) ?? ""
        if Self.value(element, kAXSubroleAttribute) as String? != kAXSecureTextFieldSubrole as String {
            let texts: [String?] = [kAXTitleAttribute, kAXValueAttribute, kAXDescriptionAttribute].map { Self.value(element, $0) }
            if let text = texts.compactMap(\.self).first(where: { !$0.isEmpty })?.prefix(Self.most - long), lines.last != String(text) {
                let control = [kAXButtonRole, kAXCheckBoxRole, kAXTextFieldRole, kAXPopUpButtonRole, "AXLink"].contains(role)
                lines.append(control ? "[\(role.dropFirst(2))] \(text)" : String(text))
                long += text.count + 1
            }
        }
        for child in Self.value(element, kAXChildrenAttribute) as [AXUIElement]? ?? [] { read(child, depth + 1) }
    }
}
