import ShedFFI
import UIKit

final class Pushes: NSObject, UIApplicationDelegate {
    static let key = "pushed"
    static let wrong = "pushTrouble"
    static var look: () async -> Void = {}
    static var ask: (Command) async -> Answer? = { _ in nil }
    private static var token: String?

    static var reached: Bool { UserDefaults.standard.bool(forKey: key) }

    static func follow() {
        if Alerts.done || Alerts.asks {
            UIApplication.shared.registerForRemoteNotifications()
        } else if reached {
            UIApplication.shared.unregisterForRemoteNotifications()
            token = nil
            UserDefaults.standard.removeObject(forKey: wrong)
            Task { await say() }
        }
    }

    static func forget() {
        UIApplication.shared.unregisterForRemoteNotifications()
        token = nil
        UserDefaults.standard.set(false, forKey: key)
        UserDefaults.standard.removeObject(forKey: wrong)
    }

    private static func say() async {
        let call = DeviceCall.hear(
            token: token ?? "", topic: Bundle.main.bundleIdentifier ?? "", sandbox: sandbox, done: Alerts.done, asks: Alerts.asks
        )
        guard case let .text(text)? = await ask(.device(call)) else { return }
        UserDefaults.standard.set(text == "reached", forKey: key)
    }

    private static let sandbox: Bool = {
        #if targetEnvironment(simulator)
            return true
        #else
        guard let file = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
              let bytes = try? Data(contentsOf: file) else { return false }
        let text = String(decoding: bytes, as: UTF8.self).filter { !$0.isWhitespace }
        return text.contains("<key>aps-environment</key><string>development</string>")
        #endif
    }()

    func application(_: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        Alerts.shared.start()
        return true
    }

    func application(_: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken given: Data) {
        UserDefaults.standard.removeObject(forKey: Self.wrong)
        Self.token = given.map { String(format: "%02x", $0) }.joined()
        Task { await Self.say() }
    }

    func application(_: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: any Error) {
        UserDefaults.standard.set(false, forKey: Self.key)
        UserDefaults.standard.set(error.localizedDescription, forKey: Self.wrong)
    }

    func application(
        _: UIApplication, didReceiveRemoteNotification _: [AnyHashable: Any]
    ) async -> UIBackgroundFetchResult {
        await Self.look()
        return .newData
    }
}
