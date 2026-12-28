import SwiftUI

struct PairView: View {
    @Environment(Model.self) private var model
    @State private var address = ""
    @State private var code = ""
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    VStack(spacing: 10) {
                        Image("Shed").resizable().frame(width: 72, height: 72).clipShape(.rect(cornerRadius: 17)).accessibilityHidden(true)
                        Text("Connect to your computer").font(.title2.bold())
                        Text("On your computer, open shed-ui, then Settings, Pair a phone, and make a pairing code.")
                            .font(.subheadline)
                            .foregroundStyle(Tone.muted)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                }
                Section {
                    TextField("https://your-computer.your-tailnet.ts.net:7795", text: $address)
                        .keyboardType(.URL)
                        .textContentType(.URL)
                        .accessibilityLabel("Address")
                    TextField("Pairing code", text: $code)
                        .textInputAutocapitalization(.characters)
                        .font(.body.monospaced())
                } footer: {
                    if let problem {
                        Text(problem).foregroundStyle(Tone.bad)
                    }
                }
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                Section {
                    Button(action: connect) {
                        HStack {
                            Text(busy ? "Connecting…" : "Connect").bold()
                            if busy { ProgressView() }
                        }
                        .frame(maxWidth: .infinity)
                    }
                    .disabled(busy || address.isEmpty || code.isEmpty)
                }
            }
            .modifier(Graphite())
        }
    }

    private func connect() {
        (busy, problem) = (true, nil)
        Task {
            do {
                try await model.pair(address: address, code: code, name: UIDevice.current.name)
            } catch {
                problem = model.message(error)
            }
            busy = false
        }
    }
}
