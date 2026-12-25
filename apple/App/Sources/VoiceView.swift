import MediaPlayer
import ShedFFI
import SwiftUI
import Voice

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
    private(set) var spot: Uttered?
    private(set) var along = true
    private var spoken: Spoken?
    private var title = ""
    private let mouth = Mouth()

    var progress: Double { mouth.progress }

    func toggle(_ id: UInt64, _ text: String, title: String, rate: Double) {
        if item == id { return stop() }
        let spoken = Spoken(message: text)
        let words = spoken.text()
        guard !words.isEmpty else { return }
        (item, paused, along, self.spoken) = (id, false, true, spoken)
        mouth.read(words, rate: Float(rate)) { [weak self] at, long in
            self?.spot = spoken.spot(at: UInt32(at), length: UInt32(long))
        } ended: { [weak self] in
            self?.forget()
        }
        mouth.broken = { [weak self] in
            self?.paused = true
            self?.announce()
        }
        self.title = title
        listen()
        announce()
    }

    private func listen() {
        let far = MPRemoteCommandCenter.shared()
        let run = { (command: MPRemoteCommand, act: @escaping @MainActor @Sendable (Reader) -> Void) in
            command.removeTarget(nil)
            command.addTarget { @Sendable [weak reader = self] _ in
                Task { @MainActor in if let reader, reader.item != nil { act(reader) } }
                return .success
            }
        }
        run(far.playCommand) { if $0.paused { $0.hold() } }
        run(far.pauseCommand) { if !$0.paused { $0.hold() } }
        run(far.togglePlayPauseCommand) { $0.hold() }
        run(far.stopCommand) { $0.stop() }
    }

    private func announce() {
        MPNowPlayingInfoCenter.default().nowPlayingInfo = item == nil ? nil : [
            MPMediaItemPropertyTitle: title,
            MPMediaItemPropertyArtist: "shed-ui",
            MPNowPlayingInfoPropertyPlaybackRate: paused ? 0.0 : 1.0,
        ]
    }

    func mark(_ id: UInt64?, _ place: String) -> Uttered? {
        guard let id, item == id, let spot, spot.place == place else { return nil }
        return spot
    }

    func go(from place: String) {
        guard let at = spoken?.wordAt(place: place, at: 0) else { return }
        mouth.jump(to: Int(at))
        paused = false
        announce()
    }

    func follow(_ on: Bool) { along = on }

    private func forget() {
        (item, spot, spoken) = (nil, nil, nil)
        announce()
    }

    func hold() {
        paused.toggle()
        if paused { mouth.pause() } else { mouth.resume() }
        announce()
    }

    func change(rate: Double) {
        mouth.change(rate: Float(rate))
        paused = false
        announce()
    }

    func stop() {
        forget()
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
            if !reader.along {
                Button("Back to the word being read", systemImage: "scope") { reader.follow(true) }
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

struct GoAlong: ViewModifier {
    let reader: Reader
    let place: ScrollViewProxy

    private var block: String? {
        guard reader.along, let item = reader.item, let spot = reader.spot else { return nil }
        return "\(item)-\(spot.place.prefix { $0 != "-" })"
    }

    func body(content: Content) -> some View {
        content
            .onScrollPhaseChange { _, now in if now == .interacting { reader.follow(false) } }
            .onChange(of: block) { _, block in
                guard let block, let item = reader.item else { return }
                withAnimation {
                    place.scrollTo("a\(item)")
                    place.scrollTo(block, anchor: .center)
                }
            }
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
                reader.toggle(id, text, title: thread?.title ?? "Reading aloud", rate: pace)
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
