import AVFAudio

@MainActor
public final class Mouth: NSObject {
    private let voice = AVSpeechSynthesizer()
    private var text = ""
    private var done = 0
    private var from = 0
    private var rate: Float = 1
    private var ended: (() -> Void)?

    override public init() {
        super.init()
        voice.delegate = self
    }

    public var progress: Double { text.isEmpty ? 0 : Double(done) / Double(text.utf16.count) }
    public var paused: Bool { voice.isPaused }

    public func read(_ text: String, rate: Float = 1, ended: @escaping () -> Void) {
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio, options: .duckOthers)
            try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        (self.text, self.rate, self.ended, done) = (text, rate, ended, 0)
        say()
    }

    public func pause() { voice.pauseSpeaking(at: .word) }
    public func resume() { voice.continueSpeaking() }

    public func change(rate: Float) {
        self.rate = rate
        if voice.isSpeaking { say() }
    }

    public func stop() {
        ended = nil
        voice.stopSpeaking(at: .immediate)
    }

    private func say() {
        let rest = String((text as NSString).substring(from: done))
        from = done
        let words = AVSpeechUtterance(string: rest)
        words.rate = min(AVSpeechUtteranceMaximumSpeechRate, AVSpeechUtteranceDefaultSpeechRate * (1 + (rate - 1) * 0.4))
        voice.stopSpeaking(at: .immediate)
        current = ObjectIdentifier(words)
        voice.speak(words)
    }

    private var current: ObjectIdentifier?

    private func moved(_ words: ObjectIdentifier, to place: Int) {
        if current == words { done = from + place }
    }

    private func finished(_ words: ObjectIdentifier) {
        guard current == words else { return }
        done = text.utf16.count
        ended?()
        ended = nil
    }
}

extension Mouth: AVSpeechSynthesizerDelegate {
    public nonisolated func speechSynthesizer(
        _: AVSpeechSynthesizer, willSpeakRangeOfSpeechString range: NSRange, utterance: AVSpeechUtterance
    ) {
        let words = ObjectIdentifier(utterance)
        Task { @MainActor in moved(words, to: range.location) }
    }

    public nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        let words = ObjectIdentifier(utterance)
        Task { @MainActor in finished(words) }
    }
}
