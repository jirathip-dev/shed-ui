import ShedFFI
import SwiftUI

func clock(_ then: UInt64) -> String {
    let date = Date(timeIntervalSince1970: TimeInterval(then))
    if Calendar.current.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
    return date.formatted(.dateTime.weekday().day().month().hour().minute())
}

struct ComputersMark: View {
    let open: (Spot) -> Void
    @Environment(Model.self) private var model

    var body: some View {
        let all = model.computers.all
        if all.count < 2 {
            HostMark()
        } else {
            Menu {
                choice("All computers", model.computers.short, chosen: model.only == nil) { model.only = nil }
                ForEach(all, id: \.id) { one in
                    let since = one.since.map { "since \(clock($0))" }
                    let about = stationAbout(station: one, since: since)
                    choice(one.name, about, chosen: model.only == one.id) { model.only = one.id }
                }
                Divider()
                Button("Linked computers", systemImage: "desktopcomputer") { open(.page("machines")) }
            } label: {
                UpTo(most: 200) {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 12) { ForEach(shown(all), id: \.id) { light($0.name, $0.light) } }
                        light(model.computers.short, model.computers.light)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Tone.fg)
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .menuOrder(.fixed)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .accessibilityLabel("Computers")
            .accessibilityValue(model.link == .online ? model.computers.spoken : "Not connected")
        }
    }

    private func shown(_ all: [Station]) -> [Station] { model.only.map { only in all.filter { $0.id == only } } ?? all }

    private func light(_ name: String, _ light: Light) -> some View {
        HStack(spacing: 6) {
            let off = model.link != .online || light == .off
            Circle().fill(off ? Tone.faint : light == .trouble ? Tone.need : Tone.ok).frame(width: 8, height: 8)
            Text(name).lineLimit(1).foregroundStyle(light == .off ? Tone.muted : Tone.fg)
        }
    }

    private func choice(_ name: String, _ about: String, chosen: Bool, act: @escaping () -> Void) -> some View {
        Toggle(isOn: Binding { chosen } set: { _ in act() }) {
            Text(name)
            Text(about)
        }
    }
}

struct FarRow: View {
    let thread: Thread
    let there: Elsewhere
    let open: () -> Void
    @Environment(Model.self) private var model

    var body: some View {
        Button(action: open) {
            ThreadRow(thread: thread, repos: model.repos(of: thread))
                .opacity(there.asleep == nil && model.link != .unpaired ? 1 : 0.55)
        }
        .listRowInsets(EdgeInsets(top: 9, leading: 14, bottom: 9, trailing: 14))
        .contextMenu {
            Button("Open", systemImage: "bubble.left", action: open)
        } preview: {
            ThreadDetails(thread: thread, repos: model.repos(of: thread), machine: there.name)
        }
    }
}
