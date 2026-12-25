import AVFAudio

public final class Tape: Sendable {
    private static let longest = Duration.seconds(300)
    private let file: URL
    private let microphones: [String]
    private let ended = AsyncStream<Void>.makeStream()

    public init(to file: URL, microphones: [String] = []) {
        (self.file, self.microphones) = (file, microphones)
    }

    public func stop() { ended.continuation.finish() }

    public func record() -> AsyncThrowingStream<Heard, Error> {
        AsyncThrowingStream { out in
            let work = Task { [self] in
                do {
                    try await run(out)
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
            out.onTermination = { _ in work.cancel() }
        }
    }

    private func run(_ out: AsyncThrowingStream<Heard, Error>.Continuation) async throws {
        try await Microphone.allowed()
        guard let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true) else {
            throw Trouble("This device cannot record")
        }
        let kept = try AVAudioFile(forWriting: file, settings: format.settings, commonFormat: .pcmFormatInt16, interleaved: true)
        let microphone = try Microphone(format, from: microphones) { try? kept.write(from: $0) } level: { out.yield(.level($0)) }
        out.yield(.listening)
        let limit = Task {
            try await Task.sleep(for: Self.longest)
            stop()
        }
        for await _ in ended.stream {}
        limit.cancel()
        microphone.stop()
        kept.close()
    }
}
