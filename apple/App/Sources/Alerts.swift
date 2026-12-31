import BackgroundTasks
import ShedFFI
import UIKit
import UserNotifications

final class Alerts: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Alerts()
    static let look = "com.jirathip.shedui.look"
    /// A tap can come before anybody can open its thread, when it started the app. It waits here.
    private var early: String?
    var open: ((String) -> Void)? {
        didSet {
            guard let open, let thread = early else { return }
            early = nil
            open(thread)
        }
    }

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
        UserDefaults.standard.set(Dictionary(threads.map { ($0.id, far($0)) }) { $1 }.filter { !$0.value.isEmpty }, forKey: "farAsks")
    }

    static func tell(_ threads: [Thread], except shown: String?) {
        guard UIApplication.shared.applicationState == .active || !Pushes.reached else { return remember(threads) }
        let known = UserDefaults.standard.dictionary(forKey: "statuses") as? [String: Int] ?? [:]
        let heard = UserDefaults.standard.dictionary(forKey: "farAsks") as? [String: [String: Int]]
        for thread in threads where thread.id != shown {
            guard let was = known[thread.id].flatMap(status) else { continue }
            let asked = asks ? farther(thread, heard.map { $0[thread.id] ?? [:] }) : nil
            guard let text = asked ?? news(thread: thread, was: was) else { continue }
            guard asked != nil || thread.status == .approval ? asks : done || (asks && thread.status == .failed) else { continue }
            let content = UNMutableNotificationContent()
            (content.title, content.body, content.sound) = (thread.title, text, .default)
            (content.threadIdentifier, content.userInfo) = (thread.id, ["thread": thread.id])
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: thread.id, content: content, trigger: nil))
        }
        remember(threads)
    }

    private static func far(_ thread: Thread) -> [String: Int] {
        let asking = thread.helpers.filter { $0.stand == .needsYou && !$0.apart }
        return Dictionary(asking.map { ($0.id, Int(clamping: $0.since)) }) { $1 }
    }

    private static func farther(_ thread: Thread, _ heard: [String: Int]?) -> String? {
        guard let heard else { return nil }
        var before = thread
        before.helpers = thread.helpers.filter { heard[$0.id] == Int(clamping: $0.since) }
        return farNews(thread: thread, was: before)
    }

    private static let statuses: [Status] = [.idle, .starting, .working, .approval, .failed]

    private static func code(_ status: Status) -> Int {
        statuses.firstIndex(of: status) ?? 0
    }

    private static func status(_ code: Int) -> Status? {
        statuses.indices.contains(code) ? statuses[code] : nil
    }

    /// iOS wants its answer on the main thread. The async form of these two gives it on another one, which ends the app.
    nonisolated func userNotificationCenter(
        _: UNUserNotificationCenter, willPresent given: UNNotification,
        withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let pushed = given.request.trigger is UNPushNotificationTrigger
        let known = pushed && given.request.content.userInfo["thread"] as? String != "test"
        nonisolated(unsafe) let done = done
        DispatchQueue.main.async { done(known ? [] : [.banner, .sound]) }
    }

    nonisolated func userNotificationCenter(
        _: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void
    ) {
        let thread = response.notification.request.content.userInfo["thread"] as? String
        nonisolated(unsafe) let done = done
        DispatchQueue.main.async {
            if let thread, thread != "test" {
                if let open = self.open { open(thread) } else { self.early = thread }
            }
            done()
        }
    }
}
