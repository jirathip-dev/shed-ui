import BackgroundTasks
import ShedFFI
import UIKit
import UserNotifications

final class Alerts: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Alerts()
    static let look = "com.jirathip.shedui.look"
    var open: (String) -> Void = { _ in }

    static var done: Bool { UserDefaults.standard.bool(forKey: "tellDone") }
    static var asks: Bool { UserDefaults.standard.bool(forKey: "tellAsks") }

    func start() {
        UNUserNotificationCenter.current().delegate = self
    }

    static func allow() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
    }

    static func plan() {
        guard done || asks else { return }
        let ask = BGAppRefreshTaskRequest(identifier: look)
        ask.earliestBeginDate = .now.addingTimeInterval(15 * 60)
        try? BGTaskScheduler.shared.submit(ask)
    }

    static func remember(_ threads: [Thread]) {
        let known = Dictionary(threads.map { ($0.id, code($0.status)) }) { $1 }
        UserDefaults.standard.set(known, forKey: "statuses")
        let guests = Dictionary(threads.compactMap { thread in thread.guest.map { (thread.id, Int($0)) } }) { $1 }
        UserDefaults.standard.set(guests, forKey: "guests")
    }

    static func tell(_ threads: [Thread], except shown: String?) {
        guard UIApplication.shared.applicationState == .active || !Pushes.reached else { return remember(threads) }
        let known = UserDefaults.standard.dictionary(forKey: "statuses") as? [String: Int] ?? [:]
        let guests = UserDefaults.standard.dictionary(forKey: "guests") as? [String: Int] ?? [:]
        for thread in threads where thread.id != shown {
            guard let was = known[thread.id].flatMap(status) else { continue }
            let wrote = guestWrote(thread: thread, before: guests[thread.id].map(UInt32.init))
            guard let text = wrote ? "A guest wrote" : news(thread: thread, was: was) else { continue }
            guard wrote || thread.status == .approval ? asks : done else { continue }
            let content = UNMutableNotificationContent()
            (content.title, content.body, content.sound) = (thread.title, text, .default)
            (content.threadIdentifier, content.userInfo) = (thread.id, ["thread": thread.id])
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: thread.id, content: content, trigger: nil))
        }
        remember(threads)
    }

    private static let statuses: [Status] = [.idle, .starting, .working, .approval, .failed]

    private static func code(_ status: Status) -> Int {
        statuses.firstIndex(of: status) ?? 0
    }

    private static func status(_ code: Int) -> Status? {
        statuses.indices.contains(code) ? statuses[code] : nil
    }

    nonisolated func userNotificationCenter(
        _: UNUserNotificationCenter, willPresent given: UNNotification
    ) async -> UNNotificationPresentationOptions {
        let pushed = given.request.trigger is UNPushNotificationTrigger
        return pushed && given.request.content.userInfo["thread"] as? String != "test" ? [] : [.banner, .sound]
    }

    nonisolated func userNotificationCenter(_: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        if let thread = response.notification.request.content.userInfo["thread"] as? String, thread != "test" {
            await MainActor.run { open(thread) }
        }
    }
}
