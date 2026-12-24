import ShedFFI
import SwiftUI
import Voice

@Observable
final class Dictation {
    enum Stage { case off, starting, loading, listening, finishing }

    private(set) var stage = Stage.off
    private(set) var text = ""
    private(set) var level: Float = 0
    private var ears: Ears?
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

    func start(language: String, done: @escaping (String, Error?) -> Void) {
        let ears = Ears(Self.source, language: language)
        (self.ears, stage, text, level) = (ears, .starting, "", 0)
        work = Task {
            var trouble: Error?
            do {
                for try await heard in ears.listen() { take(heard) }
            } catch {
                trouble = error
            }
            guard !Task.isCancelled else { return }
            stage = .off
            done(text, trouble)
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
        ears?.stop()
    }

    func cancel() {
        work?.cancel()
        ears?.stop()
        stage = .off
    }
}

struct DictationBar: View {
    let dictation: Dictation

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "waveform", variableValue: Double(dictation.level))
                .foregroundStyle(Tone.bad)
                .accessibilityHidden(true)
            Text(dictation.text.isEmpty ? dictation.note : dictation.text)
                .foregroundStyle(dictation.text.isEmpty ? Tone.muted : Tone.fg)
                .lineLimit(5)
                .truncationMode(.head)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Discard") { dictation.cancel() }
        }
        .font(.subheadline)
    }
}

@Observable
final class Reader {
    private(set) var item: UInt64?
    private(set) var paused = false
    private let mouth = Mouth()

    var progress: Double { mouth.progress }

    func toggle(_ id: UInt64, _ text: String, rate: Double) {
        if item == id { return stop() }
        let words = spokenText(text: text)
        guard !words.isEmpty else { return }
        (item, paused) = (id, false)
        mouth.read(words, rate: Float(rate)) { [weak self] in self?.item = nil }
    }

    func hold() {
        paused.toggle()
        if paused { mouth.pause() } else { mouth.resume() }
    }

    func change(rate: Double) {
        mouth.change(rate: Float(rate))
        paused = false
    }

    func stop() {
        item = nil
        mouth.stop()
    }
}

struct ReaderBar: View {
    let reader: Reader
    @AppStorage("pace") private var pace = 1.0

    var body: some View {
        HStack(spacing: 14) {
            Button(reader.paused ? "Go on" : "Pause", systemImage: reader.paused ? "play.fill" : "pause.fill") { reader.hold() }
            TimelineView(.periodic(from: .now, by: 0.25)) { _ in ProgressView(value: min(1, reader.progress)) }
            Menu("\(pace.formatted())×") {
                Picker("Speed", selection: $pace) {
                    ForEach([0.75, 1, 1.25, 1.5, 2], id: \.self) { Text("\($0.formatted())×").tag($0) }
                }
            }
            Button("Stop reading", systemImage: "xmark") { reader.stop() }
        }
        .labelStyle(.iconOnly)
        .font(.subheadline)
        .foregroundStyle(Tone.muted)
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .background(Tone.card, in: .rect(cornerRadius: 14))
        .overlay { RoundedRectangle(cornerRadius: 14).stroke(Tone.border) }
        .onChange(of: pace) { reader.change(rate: pace) }
    }
}

struct AnswerTools: View {
    let id: UInt64
    let text: String
    @Environment(Reader.self) private var reader
    @Environment(Model.self) private var model
    @AppStorage("pace") private var pace = 1.0

    var body: some View {
        let on = reader.item == id
        let thread = model.conversation?.thread
        HStack(spacing: 0) {
            Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
            Button(on ? "Stop reading" : "Read aloud", systemImage: on ? "stop.fill" : "speaker.wave.2") {
                reader.toggle(id, text, rate: pace)
            }
            if let thread {
                Button("Fork from this response", systemImage: "arrow.triangle.branch") {
                    Task { await model.fork(thread.id, at: id) }
                }
                Button("Cite", systemImage: "text.quote") { model.quote(text, in: thread.id) }
                if let parent = thread.parent {
                    Button("Add to chat", systemImage: "arrow.turn.up.left") {
                        model.quote(text, in: parent)
                        model.wanted = parent
                    }
                }
            }
        }
        .labelStyle(Reachable())
        .buttonStyle(.plain)
        .font(.caption)
        .foregroundStyle(Tone.faint)
        .padding(.leading, -12)
        .padding(.top, -8)
        .padding(.bottom, -10)
    }
}

struct VoiceSection: View {
    @AppStorage("dictation") private var dictation = true
    @AppStorage("language") private var language = ""
    @State private var known: [Locale] = []

    var body: some View {
        Section {
            Toggle("Dictation", isOn: $dictation)
            Picker("Language", selection: $language) {
                Text("The system's language").tag("")
                ForEach(known, id: \.identifier) { locale in
                    let id = locale.identifier(.bcp47)
                    Text(Locale.current.localizedString(forIdentifier: locale.identifier) ?? id).tag(id)
                }
            }
            .disabled(!dictation)
        } header: {
            Text("Voice")
        } footer: {
            Text("Speech stays on this device. The first use of a language gets its model once.")
        }
        .task { known = await Ears.languages() }
    }
}
