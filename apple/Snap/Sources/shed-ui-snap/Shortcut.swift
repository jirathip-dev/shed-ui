import Carbon.HIToolbox

struct Shortcut {
    private static let keys: [String: Int] = [
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F, "g": kVK_ANSI_G,
        "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L, "m": kVK_ANSI_M, "n": kVK_ANSI_N,
        "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R, "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U,
        "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X, "y": kVK_ANSI_Y, "z": kVK_ANSI_Z, "0": kVK_ANSI_0, "1": kVK_ANSI_1,
        "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4, "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8,
        "9": kVK_ANSI_9, "space": kVK_Space, "enter": kVK_Return, "tab": kVK_Tab, "escape": kVK_Escape, "f1": kVK_F1, "f2": kVK_F2,
        "f3": kVK_F3, "f4": kVK_F4, "f5": kVK_F5, "f6": kVK_F6, "f7": kVK_F7, "f8": kVK_F8, "f9": kVK_F9, "f10": kVK_F10,
        "f11": kVK_F11, "f12": kVK_F12, "-": kVK_ANSI_Minus, "=": kVK_ANSI_Equal, ",": kVK_ANSI_Comma, ".": kVK_ANSI_Period,
        "/": kVK_ANSI_Slash, ";": kVK_ANSI_Semicolon, "'": kVK_ANSI_Quote, "[": kVK_ANSI_LeftBracket, "]": kVK_ANSI_RightBracket,
        "\\": kVK_ANSI_Backslash, "`": kVK_ANSI_Grave,
    ]
    private static let held = ["cmd": cmdKey, "shift": shiftKey, "alt": optionKey, "ctrl": controlKey]

    let key: UInt32
    let modifiers: UInt32

    init(_ text: String) throws {
        let minus = text.hasSuffix("--")
        var parts = (minus ? String(text.dropLast(2)) : text).split(separator: "-").map(String.init)
        let last = minus ? "-" : parts.popLast() ?? ""
        let modifiers = parts.map { Self.held[$0] }
        guard let key = Self.keys[last], !modifiers.contains(nil), !modifiers.isEmpty else {
            throw Trouble("“\(text)” cannot work in other apps. Choose keys with ⌘, ⌃, ⌥ or ⇧")
        }
        self.key = UInt32(key)
        self.modifiers = UInt32(modifiers.compactMap(\.self).reduce(0, |))
    }

    func listen() throws {
        var kind = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetEventDispatcherTarget(), { _, _, _ in
            Task { @MainActor in await pressed() }
            return noErr
        }, 1, &kind, nil, nil)
        var made: EventHotKeyRef?
        let id = EventHotKeyID(signature: OSType(0x7368_6564), id: 1)
        guard RegisterEventHotKey(key, modifiers, id, GetEventDispatcherTarget(), 0, &made) == noErr else {
            throw Trouble("Another app uses this shortcut already")
        }
    }
}
