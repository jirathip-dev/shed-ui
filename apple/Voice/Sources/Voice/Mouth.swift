import AVFAudio

@MainActor
public final class Mouth: NSObject {
    private let voice = AVSpeechSynthesizer()
    private var text = ""
    private var done = 0
    private var from = 0
    private var rate: Float = 1
    private var heard: ((Int, Int) -> Void)?
    private var ended: (() -> Void)?
    public var broken: (() -> Void)?

    override public init() {
        super.init()
        voice.delegate = self
        #if os(iOS)
            NotificationCenter.default.addObserver(
                self, selector: #selector(interrupted), name: AVAudioSession.interruptionNotification, object: nil
            )
        #endif
    }

    #if os(iOS)
        @objc private nonisolated func interrupted(_ news: Notification) {
            let kind = news.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            guard kind == AVAudioSession.InterruptionType.began.rawValue else { return }
            Task { @MainActor in
                guard ended != nil else { return }
                voice.pauseSpeaking(at: .immediate)
                broken?()
            }
        }
    #endif

    private func release() {
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    public var progress: Double { text.isEmpty ? 0 : Double(done) / Double(text.utf16.count) }
    public var paused: Bool { voice.isPaused }

    public func read(
        _ text: String, rate: Float = 1, heard: @escaping (Int, Int) -> Void, ended: @escaping () -> Void
    ) {
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
            try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        (self.text, self.rate, self.heard, self.ended, done) = (text, rate, heard, ended, 0)
        say()
    }

    public func pause() { voice.pauseSpeaking(at: .word) }
    public func resume() { voice.continueSpeaking() }

    public func change(rate: Float) {
        self.rate = rate
        if voice.isSpeaking { say() }
    }

    public func jump(to place: Int) {
        done = min(max(place, 0), text.utf16.count)
        say()
    }

    public func stop() {
        let reading = ended != nil
        (heard, ended) = (nil, nil)
        voice.stopSpeaking(at: .immediate)
        if reading { release() }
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

    private func moved(_ words: ObjectIdentifier, to range: NSRange) {
        guard current == words else { return }
        done = from + range.location
        heard?(done, range.length)
    }

    private func finished(_ words: ObjectIdentifier) {
        guard current == words else { return }
        done = text.utf16.count
        ended?()
        ended = nil
        release()
    }
}

extension Mouth: AVSpeechSynthesizerDelegate {
    public nonisolated func speechSynthesizer(
        _: AVSpeechSynthesizer, willSpeakRangeOfSpeechString range: NSRange, utterance: AVSpeechUtterance
    ) {
        let words = ObjectIdentifier(utterance)
        Task { @MainActor in moved(words, to: range) }
    }

    public nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        let words = ObjectIdentifier(utterance)
        Task { @MainActor in finished(words) }
    }
}
