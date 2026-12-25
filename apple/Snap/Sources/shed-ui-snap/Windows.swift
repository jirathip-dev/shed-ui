import AppKit
import ScreenCaptureKit

struct Seen: Encodable {
    let id: UInt32
    let app: String
    let title: String
    let pid: Int32
}

struct Trouble: LocalizedError {
    let errorDescription: String?

    init(_ text: String) { errorDescription = text }
}

func ordered() -> [Seen] {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return all.compactMap { one in
        guard one[kCGWindowLayer as String] as? Int == 0, let id = one[kCGWindowNumber as String] as? UInt32,
              let pid = one[kCGWindowOwnerPID as String] as? Int32, pid != getppid(),
              let place = one[kCGWindowBounds as String] as? [String: CGFloat], place["Width"] ?? 0 > 60, place["Height"] ?? 0 > 60
        else { return nil }
        return Seen(id: id, app: one[kCGWindowOwnerName as String] as? String ?? "", title: one[kCGWindowName as String] as? String ?? "", pid: pid)
    }
}

func picture(of id: UInt32) async throws -> Data {
    guard CGPreflightScreenCaptureAccess() else { throw Trouble("Allow screen recording for shed-ui in System Settings first") }
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
    guard let window = content.windows.first(where: { $0.windowID == id }) else { throw Trouble("That window is closed") }
    let filter = SCContentFilter(desktopIndependentWindow: window)
    let setup = SCStreamConfiguration()
    let scale = CGFloat(filter.pointPixelScale)
    (setup.width, setup.height) = (Int(window.frame.width * scale), Int(window.frame.height * scale))
    (setup.showsCursor, setup.ignoreShadowsSingleWindow) = (false, true)
    let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: setup)
    guard let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
        throw Trouble("The picture could not be kept")
    }
    return png
}
