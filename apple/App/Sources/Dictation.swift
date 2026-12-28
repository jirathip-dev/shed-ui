import ShedFFI
import SwiftUI
import Voice

enum Writes: String, CaseIterable {
    case near, service, sound

    var name: LocalizedStringKey {
        switch self {
        case .near: "This device"
        case .service: "A speech service"
        case .sound: "The model"
        }
    }

    var about: LocalizedStringKey {
        switch self {
        case .near: "Speech stays on this device. The first use of a language gets its model once."
        case .service: "The recording goes through your computer to the service chosen there, and is not kept."
        case .sound: "The recording itself goes with the message, for models that listen."
        }
    }
}

@Observable
final class Dictation {
    enum Stage { case off, starting, loading, listening, finishing }

    private(set) var stage = Stage.off
    private(set) var text = ""
    private(set) var level: Float = 0
    private var finish: (() -> Void)?
    private var work: Task<Void, Never>?

    var on: Bool { stage != .off }

    var note: String {
        switch stage {
        case .off, .starting: "Starting the microphone"
        case .loading: "Getting the speech model; this happens once"
        case .listening: "Listening"
        case .finishing: "Writing it down"
        }
    }

    private static var source: Source {
        #if DEBUG
            if let file = ProcessInfo.processInfo.environment["SHED_UI_SPEECH"] { return .file(URL(filePath: file)) }
        #endif
        return .microphone
    }

    private static var microphones: [String] {
        UserDefaults.standard.string(forKey: "microphone").flatMap { $0.isEmpty ? nil : [$0] } ?? []
    }

    func write(language: String, model: Model, done: @escaping (String, Error?) -> Void) {
        let ears = Ears(Self.source, language: language, microphones: Self.microphones)
        let hints = Task {
            if case let .names(words)? = try? await model.attempt(.write(.words)), !words.isEmpty { ears.expect(words) }
        }
        begin(stop: ears.stop, ears.listen()) { trouble in
            hints.cancel()
            done(self.text, trouble)
        }
    }

    func record(done: @escaping (Data?, Error?) async -> Void) {
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).wav")
        let tape = Tape(to: file, microphones: Self.microphones)
        begin(stop: tape.stop, tape.record()) { trouble in
            let sound = try? Data(contentsOf: file)
            try? FileManager.default.removeItem(at: file)
            await done(trouble == nil ? sound : nil, trouble)
        }
    }

    private func begin(
        stop: @escaping () -> Void, _ stream: AsyncThrowingStream<Heard, Error>, done: @escaping (Error?) async -> Void
    ) {
        (finish, stage, text, level) = (stop, .starting, "", 0)
        work = Task {
            var trouble: Error?
            do {
                for try await heard in stream { take(heard) }
            } catch {
                trouble = error
            }
            guard !Task.isCancelled else { return }
            stage = .finishing
            await done(trouble)
            if !Task.isCancelled { stage = .off }
        }
    }

    private func take(_ heard: Heard) {
        switch heard {
        case .loading: stage = .loading
        case .listening: if stage != .finishing { stage = .listening }
        case let .level(now): level = now
        case let .text(now): text = now
        }
    }

    func stop() {
        stage = .finishing
        finish?()
    }

    func cancel() {
        work?.cancel()
        finish?()
        stage = .off
    }
}

struct VoiceSection: View {
    @Environment(Model.self) private var model
    @AppStorage("dictation") private var dictation = true
    @AppStorage("language") private var language = ""
    @AppStorage("microphone") private var microphone = ""
    @AppStorage("writes") private var writes = Writes.near
    @State private var known: [Locale] = []
    @State private var inputs: [Inlet] = []

    var body: some View {
        Section {
            Toggle("Dictation", isOn: $dictation).tint(Tone.ok)
            if dictation {
                Picker("Written down by", selection: $writes) {
                    ForEach(Writes.allCases, id: \.self) { Text($0.name).tag($0) }
                }
                languages
                Picker("Microphone", selection: $microphone) {
                    Text("The system's choice").tag("")
                    ForEach(inputs, id: \.id) { Text($0.name).tag($0.id) }
                    if !microphone.isEmpty, !inputs.contains(where: { $0.id == microphone }) {
                        Text("Not connected").tag(microphone)
                    }
                }
                if model.snapshot != nil {
                    NavigationLink("Words and speech service", value: "speech")
                }
            }
        } header: {
            Text("Voice")
        } footer: {
            Text(writes.about)
        }
        .task {
            inputs = Inlet.all()
            known = await Ears.languages()
        }
    }

    private var languages: some View {
        Picker("Language", selection: $language) {
            Text("The system's language").tag("")
            ForEach(known, id: \.identifier) { locale in
                let id = locale.identifier(.bcp47)
                Text(Locale.current.localizedString(forIdentifier: locale.identifier) ?? id).tag(id)
            }
        }
    }
}
