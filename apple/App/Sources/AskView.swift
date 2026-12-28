import ShedFFI
import SwiftUI

struct Asked: Identifiable {
    let id = UUID()
    let action: Action
    var note: String?
}

struct AskView: View {
    let asked: Asked
    let take: (Outcome) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var filled: [String: String]
    @State private var why: String?
    @State private var busy = false

    init(asked: Asked, take: @escaping (Outcome) -> Void) {
        (self.asked, self.take) = (asked, take)
        _filled = State(initialValue: Dictionary(asked.action.inputs.map { ($0.key, $0.value) }) { $1 })
    }

    var body: some View {
        NavigationStack {
            Form {
                if let note = asked.note { Section { MessageView(text: note) } }
                ForEach(asked.action.inputs.filter { isAsked(input: $0, filled: given) }, id: \.key) { input in
                    Section { field(input) } header: {
                        if input.kind != .switch, input.kind != .choice { Text(input.label).textCase(nil) }
                    } footer: {
                        if [.switch, .choice, .many].contains(input.kind) { Text(input.hint) }
                    }
                }
                if let confirm = asked.action.confirm { Section { Text(confirm).foregroundStyle(Tone.muted) } }
                if let why { Section { FailureCard(text: why) }.listRowInsets(EdgeInsets()) }
            }
            .modifier(Graphite())
            .navigationTitle(asked.action.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button("Done", action: send).tint(asked.action.tone == .bad ? Tone.bad : Tone.primary)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }

    private func value(_ key: String) -> Binding<String> {
        Binding { filled[key] ?? "" } set: { filled[key] = $0 }
    }

    @ViewBuilder private func field(_ input: Input) -> some View {
        switch input.kind {
        case .line:
            TextField(input.hint, text: value(input.key)).textInputAutocapitalization(.never).autocorrectionDisabled()
                .accessibilityLabel(input.label)
        case .text:
            TextField(input.hint, text: value(input.key), axis: .vertical).lineLimit(3 ... 12).accessibilityLabel(input.label)
        case .secret:
            SecureField(input.hint, text: value(input.key)).textContentType(.password).accessibilityLabel(input.label)
        case .switch:
            Toggle(input.label, isOn: Binding { filled[input.key] == "true" } set: { filled[input.key] = $0 ? "true" : "false" }).tint(Tone.ok)
        case .many:
            ForEach(input.options, id: \.id) { option in
                let on = (filled[input.key] ?? "").split(separator: ",").contains(Substring(option.id))
                Button {
                    filled[input.key] = toggled(value: filled[input.key] ?? "", id: option.id)
                } label: {
                    HStack {
                        Text(option.name).foregroundStyle(Tone.fg)
                        Spacer()
                        if on { Image(systemName: "checkmark").foregroundStyle(Tone.primary) }
                    }
                }
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        case .choice:
            Picker(input.label, selection: value(input.key)) {
                ForEach(input.options, id: \.id) { Text($0.name).tag($0.id) }
            }
        }
    }

    private var given: [Arg] {
        asked.action.inputs.map { Arg(key: $0.key, value: filled[$0.key] ?? "") }
    }

    private func send() {
        (busy, why) = (true, nil)
        Task {
            defer { busy = false }
            do {
                let answer = try await model.attempt(.page(.act(act: asked.action.act, args: asked.action.args + given)))
                dismiss()
                if case let .outcome(outcome) = answer { take(outcome) }
            } catch {
                why = model.message(error)
            }
        }
    }
}
