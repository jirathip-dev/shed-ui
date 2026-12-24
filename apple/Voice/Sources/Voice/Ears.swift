import AVFAudio
import Speech

public enum Heard: Sendable {
    case loading
    case listening
    case level(Float)
    case text(String)
}

public struct Trouble: LocalizedError {
    public let errorDescription: String?

    init(_ text: String) { errorDescription = text }
}

private enum Kind {
    case speech(SpeechTranscriber)
    case dictation(DictationTranscriber)

    var module: any SpeechModule {
        switch self {
        case let .speech(module): module
        case let .dictation(module): module
        }
    }

    static func hearing(_ locale: Locale) async throws -> Kind {
        if SpeechTranscriber.isAvailable, let known = await SpeechTranscriber.supportedLocale(equivalentTo: locale) {
            return .speech(SpeechTranscriber(locale: known, preset: .progressiveTranscription))
        }
        if let known = await DictationTranscriber.supportedLocale(equivalentTo: locale) {
            return .dictation(DictationTranscriber(locale: known, preset: .progressiveLongDictation))
        }
        throw Trouble("This device cannot write down \(Locale.current.localizedString(forIdentifier: locale.identifier) ?? "that language")")
    }

    func read(_ found: (String, Bool) -> Void) async throws {
        switch self {
        case let .speech(module):
            for try await result in module.results { found(String(result.text.characters), result.isFinal) }
        case let .dictation(module):
            for try await result in module.results { found(String(result.text.characters), result.isFinal) }
        }
    }
}

public enum Source: Sendable {
    case microphone
    case file(URL)
}

public final class Ears: Sendable {
    private let source: Source
    private let locale: Locale
    private let ended = AsyncStream<Void>.makeStream()

    public init(_ source: Source = .microphone, language: String = "") {
        self.source = source
        locale = language.isEmpty ? .current : Locale(identifier: language)
    }

    public static func languages() async -> [Locale] {
        var known: [String: Locale] = [:]
        for locale in await DictationTranscriber.supportedLocales { known[locale.identifier(.bcp47)] = locale }
        if SpeechTranscriber.isAvailable {
            for locale in await SpeechTranscriber.supportedLocales { known[locale.identifier(.bcp47)] = locale }
        }
        let name = { (locale: Locale) in Locale.current.localizedString(forIdentifier: locale.identifier) ?? locale.identifier }
        return known.values.sorted { name($0) < name($1) }
    }

    public func stop() { ended.continuation.finish() }

    public func listen() -> AsyncThrowingStream<Heard, Error> {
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
        if case .microphone = source, await !AVAudioApplication.requestRecordPermission() {
            throw Trouble("Allow the microphone in the system settings first")
        }
        let kind = try await Kind.hearing(locale)
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [kind.module]) {
            out.yield(.loading)
            try await request.downloadAndInstall()
        }
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [kind.module]) else {
            throw Trouble("This device has no speech model")
        }
        let analyzer = SpeechAnalyzer(modules: [kind.module])
        let said = Task {
            var settled = ""
            try await kind.read { text, final in
                out.yield(.text((settled + text).trimmingCharacters(in: .whitespaces)))
                if final { settled += text }
            }
        }
        try await withTaskCancellationHandler {
            switch source {
            case let .file(url):
                out.yield(.listening)
                try await analyzer.start(inputAudioFile: AVAudioFile(forReading: url), finishAfterFile: true)
            case .microphone:
                let microphone = try Microphone(format) { out.yield(.level($0)) }
                try await analyzer.start(inputSequence: microphone.input)
                out.yield(.listening)
                for await _ in ended.stream {}
                microphone.stop()
                try await analyzer.finalizeAndFinishThroughEndOfInput()
            }
            try await said.value
        } onCancel: {
            said.cancel()
            Task { await analyzer.cancelAndFinishNow() }
        }
    }
}
