import ShedFFI
import SwiftUI

struct SettingsView: View {
    let thread: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @AppStorage("look") private var look = Look.system
    @AppStorage("tellDone") private var tellDone = false
    @AppStorage("tellAsks") private var tellAsks = false
    @AppStorage("follow") private var follow = Follow.steer
    @AppStorage(Calls.key) private var calls = Calls.all
    @AppStorage(Tone.blueKey) private var blue = false
    @AppStorage("calm") private var calm = false
    @AppStorage(Progressing.key) private var progress = false
    @AppStorage(Pushes.key) private var pushed = false
    @AppStorage(Pushes.wrong) private var refused = ""
    @State private var leaving = false
    @State private var path: [String] = []
    @State private var seek = ""

    var body: some View {
        NavigationStack(path: $path) {
            Form {
                if fits("appearance look dark light system") {
                    Section("Appearance") {
                        Picker("Appearance", selection: $look) {
                            ForEach(Look.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
                        }
                        .pickerStyle(.segmented)
                    }
                }
                if fits("changes colours green red blue orange white space diff") {
                    Section("Changes") {
                        Picker("Colours", selection: $blue) {
                            Text("Green and red").tag(false)
                            Text("Blue and orange").tag(true)
                        }
                        Toggle("Hide changes of white space", isOn: $calm).tint(Tone.ok)
                    }
                }
                if !seek.isEmpty {
                    ForEach(findStops(query: seek), id: \.place) { stop in
                        NavigationLink(value: stop.place) { StopRow(stop: stop, found: true) }
                    }
                } else {
                    pages
                }
                if fits("notifications tell lock screen progress push alerts") {
                    Section {
                        Toggle("When work is done", isOn: $tellDone).tint(Tone.ok)
                        Toggle("When a thread needs you or fails", isOn: $tellAsks).tint(Tone.ok)
                        Toggle("Progress on the Lock Screen", isOn: $progress).tint(Tone.ok)
                        if !refused.isEmpty, tellDone || tellAsks {
                            Text("iOS did not turn on notifications from your computer: \(refused)").font(.footnote).foregroundStyle(Tone.bad)
                        }
                    } header: {
                        Text("Notifications")
                    } footer: {
                        Text(pushed ? "Your computer tells this phone at once, also while the app is closed."
                            : "While the app is closed, iOS decides how often it may look, so these can come late. Set up Phone notifications "
                            + "above and your computer tells this phone at once.")
                    }
                }
                if fits("chat messages steer queue send") {
                    Section {
                        Picker("Messages while the agent works", selection: $follow) {
                            ForEach(Follow.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
                        }
                    } header: {
                        Text("Chat")
                    } footer: {
                        Text("Steer adds them to the running turn, if the agent takes them. Queue holds them for the next turn. "
                            + "Hold the send button for the other one.")
                    }
                }
                if fits("chat tool calls failed zen") {
                    Section {
                        Picker("Tool calls in chat", selection: $calls) {
                            ForEach(Calls.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
                        }
                    } footer: {
                        Text("“Failed” shows a call while it runs and keeps it when it did not work. “Zen” shows only what you wrote "
                            + "and the final replies. Questions and errors always show.")
                    }
                }
                if fits("voice dictation microphone read aloud speech") { VoiceSection() }
                if fits("connection disconnect computer version shed") {
                    Section {
                        LabeledContent("Computer", value: model.snapshot?.host ?? model.service?.host ?? "")
                        LabeledContent("shed", value: model.snapshot?.shed ?? "Not running")
                        LabeledContent("shed-ui", value: model.snapshot?.version ?? "")
                        Button("Disconnect", role: .destructive) { leaving = true }
                    } header: {
                        Text("Connection")
                    } footer: {
                        Text("To stop this device from ever connecting again, remove it in the settings there, under Pair a phone.")
                    }
                }
            }
            .modifier(Graphite())
            .searchable(text: $seek, placement: .navigationBarDrawer(displayMode: .always), prompt: "Find a setting")
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
            .navigationDestination(for: String.self) { PageView(place: $0) }
        }
        .environment(\.way, Way(place: { path.append($0) }, thread: open))
        .preferredColorScheme(look.scheme)
        .onChange(of: calls) { model.reread() }
        .onChange(of: progress) { Progressing.shared.follow(Glance.load()) }
        .onChange(of: tellDone) { heed(tellDone) }
        .onChange(of: tellAsks) { heed(tellAsks) }
        .confirmationDialog("Disconnect from your computer?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Disconnect", role: .destructive) {
                dismiss()
                model.disconnect()
            }
        }
    }

    @ViewBuilder private var pages: some View {
        let all = stops(settings: true)
        ForEach(all.map(\.group).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }, id: \.self) { group in
            Section(group) {
                ForEach(all.filter { $0.group == group }, id: \.place) { stop in
                    NavigationLink(value: stop.place) { StopRow(stop: stop) }
                }
            }
        }
    }

    private func fits(_ words: String) -> Bool {
        seek.isEmpty || words.localizedCaseInsensitiveContains(seek)
    }

    private func open(_ id: String) {
        dismiss()
        thread(id)
    }

    private func heed(_ on: Bool) {
        guard on else { return Pushes.follow() }
        Task {
            guard await !Alerts.allow() else { return Pushes.follow() }
            (tellDone, tellAsks) = (false, false)
            model.trouble = "Allow notifications for shed-ui in the Settings app first"
        }
    }
}
