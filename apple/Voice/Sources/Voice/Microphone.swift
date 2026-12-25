import AVFAudio

final class Microphone {
    private let engine = AVAudioEngine()

    static func allowed() async throws {
        if await !AVAudioApplication.requestRecordPermission() {
            throw Trouble("Allow the microphone in the system settings first")
        }
    }

    init(
        _ format: AVAudioFormat, from wanted: [String], take: @escaping @Sendable (AVAudioPCMBuffer) -> Void,
        level: @escaping @Sendable (Float) -> Void
    ) throws {
        #if os(iOS)
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.record, mode: .measurement, options: [.duckOthers, .allowBluetoothHFP])
            try session.setActive(true, options: .notifyOthersOnDeactivation)
            try Inlet.use(wanted)
        #else
            try Inlet.use(wanted, in: engine.inputNode)
        #endif
        let natural = engine.inputNode.outputFormat(forBus: 0)
        guard natural.sampleRate > 0, let converter = AVAudioConverter(from: natural, to: format) else {
            throw Trouble("There is no microphone")
        }
        converter.primeMethod = .none
        let tap = Tap(converter: converter, format: format, give: take, level: level)
        engine.inputNode.installTap(onBus: 0, bufferSize: 4096, format: natural) { @Sendable buffer, _ in tap.take(buffer) }
        engine.prepare()
        try engine.start()
    }

    func stop() {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    deinit { if engine.isRunning { stop() } }
}

private final class Tap: @unchecked Sendable {
    private let converter: AVAudioConverter
    private let format: AVAudioFormat
    private let give: @Sendable (AVAudioPCMBuffer) -> Void
    private let level: @Sendable (Float) -> Void

    init(
        converter: AVAudioConverter, format: AVAudioFormat, give: @escaping @Sendable (AVAudioPCMBuffer) -> Void,
        level: @escaping @Sendable (Float) -> Void
    ) {
        (self.converter, self.format, self.give, self.level) = (converter, format, give, level)
    }

    func take(_ buffer: AVAudioPCMBuffer) {
        level(loudness(buffer))
        let room = AVAudioFrameCount(Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate) + 32
        guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: room) else { return }
        nonisolated(unsafe) var next: AVAudioPCMBuffer? = buffer
        converter.convert(to: out, error: nil) { _, status in
            status.pointee = next == nil ? .noDataNow : .haveData
            defer { next = nil }
            return next
        }
        if out.frameLength > 0 { give(out) }
    }

    private func loudness(_ buffer: AVAudioPCMBuffer) -> Float {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        let sum = (0 ..< Int(buffer.frameLength)).reduce(Float(0)) { $0 + samples[$1] * samples[$1] }
        return min(1, (sum / Float(buffer.frameLength)).squareRoot() * 8)
    }
}
