import ShedFFI
import SwiftUI

struct LimitCard: View {
    let thread: ShedFFI.Thread
    let limit: Limit
    @Environment(Model.self) private var model

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { _ in
            VStack(alignment: .leading, spacing: 8) {
                Label("Usage limit reached", systemImage: "gauge.with.dots.needle.100percent").foregroundStyle(Tone.warn)
                Text(told).foregroundStyle(Tone.muted)
                ScrollView(.horizontal) {
                    HStack(spacing: 14) { actions }
                }
                .scrollIndicators(.hidden)
            }
            .font(.footnote)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            .background(Tone.warn.opacity(0.09), in: .rect(cornerRadius: 12))
        }
    }

    private var ahead: UInt64? { limit.resets.flatMap { $0 > now() ? $0 : nil } }

    private var told: String {
        if let at = limit.resume { return "Goes on by itself \(day(at))" }
        if let at = ahead { return "Resets \(day(at))" }
        return limit.resets == nil ? "The agent did not say when it resets" : "The limit has reset"
    }

    @ViewBuilder private var actions: some View {
        Button("Resume now") { model.tell(.limit(.resume(thread: thread.id))) }.fontWeight(.medium)
        if limit.resume != nil {
            Button("Cancel") { model.tell(.limit(.atReset(thread: thread.id, resume: false))) }
        } else if ahead != nil {
            Button("Resume at reset") { model.tell(.limit(.atReset(thread: thread.id, resume: true))) }
        }
        if let ahead, thread.snoozed == nil {
            Button("Snooze until reset") { model.tell(.thread(.snooze(thread: thread.id, until: ahead))) }
        }
    }

    private func day(_ at: UInt64) -> String {
        Date(timeIntervalSince1970: TimeInterval(at)).formatted(.dateTime.weekday().day().month().hour().minute())
    }
}
