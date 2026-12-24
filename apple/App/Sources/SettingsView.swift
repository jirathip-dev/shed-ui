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
    @State private var leaving = false
    @State private var path: [String] = []

    var body: some View {
        NavigationStack(path: $path) {
            Form {
                Section("Appearance") {
                    Picker("Appearance", selection: $look) {
                        ForEach(Look.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
                    }
                    .pickerStyle(.segmented)
                }
                let all = stops(settings: true)
                ForEach(all.map(\.group).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }, id: \.self) { group in
                    Section(group) {
                        ForEach(all.filter { $0.group == group }, id: \.place) { stop in
                            NavigationLink(value: stop.place) { Label(stop.name, systemImage: stop.glyph.symbol ?? "circle") }
                        }
                    }
                }
                Section {
                    Toggle("When a thread finishes", isOn: $tellDone)
                    Toggle("When a thread needs an answer", isOn: $tellAsks)
                } header: {
                    Text("Notifications")
                } footer: {
                    Text("While the app is closed, iOS decides how often it may look, so these can come late.")
                }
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
                VoiceSection()
                Section {
                    LabeledContent("Mac", value: model.snapshot?.host ?? model.service?.host ?? "")
                    LabeledContent("shed", value: model.snapshot?.shed ?? "Not running")
                    LabeledContent("shed-ui", value: model.snapshot?.version ?? "")
                    Button("Disconnect", role: .destructive) { leaving = true }
                } header: {
                    Text("Connection")
                } footer: {
                    Text("To stop this device from ever connecting again, remove it under Devices on your Mac.")
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } } }
            .navigationDestination(for: String.self) { PageView(place: $0) }
        }
        .environment(\.way, Way(place: { path.append($0) }, thread: open))
        .preferredColorScheme(look.scheme)
        .onChange(of: tellDone) { if tellDone { permit() } }
        .onChange(of: tellAsks) { if tellAsks { permit() } }
        .confirmationDialog("Disconnect from your Mac?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Disconnect", role: .destructive) {
                dismiss()
                model.disconnect()
            }
        }
    }

    private func open(_ id: String) {
        dismiss()
        thread(id)
    }

    private func permit() {
        Task {
            guard await !Alerts.allow() else { return }
            (tellDone, tellAsks) = (false, false)
            model.trouble = "Allow notifications for shed-ui in the Settings app first"
        }
    }
}
