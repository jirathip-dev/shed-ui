import ShedFFI
import SwiftUI
import WebKit

@MainActor @Observable
final class AppletPage {
    struct Question: Identifiable {
        let wanted: Wanted
        let text: String
        var id: UInt64 { wanted.id }
    }

    let applet: Applet
    private(set) var page: WebPage?
    private(set) var gone = false
    private(set) var high: CGFloat = 200
    private(set) var questions: [Question] = [] {
        didSet { if questions.first?.id != oldValue.first?.id { asked = .now } }
    }
    private var asked = Date.now
    private(set) var link: (wanted: Wanted, url: URL, answer: String)?
    var whole = false {
        didSet { if whole != oldValue { run(appletFill(whole: whole)) } }
    }

    init(_ applet: Applet) {
        self.applet = applet
    }

    func show(_ model: Model, dark: Bool) async {
        if page == nil {
            let kept = await model.download(applet.file).map { String(decoding: $0, as: UTF8.self) }
            guard let html = kept.flatMap({ appletPage(kept: $0, dark: dark) }) else {
                gone = true
                return
            }
            var configuration = WebPage.Configuration()
            configuration.websiteDataStore = .nonPersistent()
            let made = WebPage(configuration: configuration, navigationDecider: StayHere { _ in })
            made.load(html: html, baseURL: URL(string: "about:blank")!)
            page = made
        } else {
            run(appletLook(dark: dark))
        }
        while !Task.isCancelled {
            await listen(model)
            try? await Task.sleep(for: .milliseconds(150))
        }
    }

    private func listen(_ model: Model) async {
        let text = try? await page?.callJavaScript("return \(appletTake())") as? String
        guard let taken = text.flatMap({ appletTaken(text: $0) }) else { return }
        high = CGFloat(taken.high)
        for wanted in taken.asks {
            if let mode = wanted.mode {
                whole = mode == "fullscreen"
                answer(wanted, appletSized(whole: whole))
            } else {
                Task { await pass(wanted, sure: false, model) }
            }
        }
    }

    private func pass(_ wanted: Wanted, sure: Bool, _ model: Model) async {
        guard let thread = model.current else { return }
        do {
            let ask = AppletCall.ask(thread: thread, file: applet.file, body: wanted.body, sure: sure)
            guard case let .applet(told) = try await model.attempt(.applet(ask)) else { return }
            if let text = told.question {
                questions.append(Question(wanted: wanted, text: text))
            } else if let url = told.link.flatMap(URL.init(string:)) {
                link = (wanted, url, told.answer ?? "")
            } else {
                answer(wanted, told.answer ?? "")
            }
        } catch {
            answer(wanted, appletRefusal(why: error.localizedDescription))
        }
    }

    func decide(_ yes: Bool, _ model: Model) {
        guard !questions.isEmpty, asked.timeIntervalSinceNow < -0.6 else { return }
        let wanted = questions.removeFirst().wanted
        if yes {
            Task { await pass(wanted, sure: true, model) }
        } else {
            answer(wanted, appletRefusal(why: "The person declined"))
        }
    }

    func follow(_ open: OpenURLAction?) {
        guard let (wanted, url, answer) = link else { return }
        link = nil
        open?(url)
        self.answer(wanted, open == nil ? appletRefusal(why: "The person declined") : answer)
    }

    private func answer(_ wanted: Wanted, _ text: String) {
        run(appletGive(id: wanted.id, answer: text))
    }

    private func run(_ script: String) {
        Task { _ = try? await page?.callJavaScript(script) }
    }
}

struct AppletView: View {
    @State private var shown: AppletPage
    @Environment(Model.self) private var model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL

    init(applet: Applet) {
        _shown = State(initialValue: AppletPage(applet))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(shown.applet.title).font(.subheadline.weight(.medium)).lineLimit(1)
                Text(shown.applet.server).font(.footnote).foregroundStyle(Tone.muted).lineLimit(1)
                Spacer()
                Button("Full screen", systemImage: "arrow.up.left.and.arrow.down.right") { shown.whole = true }
                    .labelStyle(.iconOnly)
                    .disabled(shown.page == nil)
            }
            if shown.gone {
                Text("This view could not be loaded").font(.footnote).foregroundStyle(Tone.muted)
            } else if shown.whole {
                Text("Shown in full screen").font(.footnote).foregroundStyle(Tone.muted)
            } else {
                paper.scrollDisabled(true).frame(height: shown.high).clipShape(.rect(cornerRadius: 8))
                asking
            }
        }
        .padding(12)
        .background(Tone.card, in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Tone.border))
        .task(id: scheme) { await shown.show(model, dark: scheme == .dark) }
        .sheet(isPresented: $shown.whole) { large }
    }

    @ViewBuilder private var paper: some View {
        if let page = shown.page { WebView(page) } else { ProgressView().frame(maxWidth: .infinity) }
    }

    private var large: some View {
        NavigationStack {
            VStack(spacing: 8) {
                paper
                asking.padding(.horizontal, 12)
            }
            .navigationTitle(shown.applet.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { shown.whole = false } }
        }
    }

    @ViewBuilder private var asking: some View {
        if let question = shown.questions.first {
            choice(question.text, yes: "Allow") { shown.decide($0, model) }.id(question.id)
        } else if let link = shown.link {
            choice("Open \(link.url.absoluteString)?", yes: "Open") { shown.follow($0 ? openURL : nil) }
        }
    }

    private func choice(_ text: String, yes: LocalizedStringKey, _ decide: @escaping (Bool) -> Void) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ScrollView { Text(text).font(.footnote).frame(maxWidth: .infinity, alignment: .leading) }
                .frame(maxHeight: 140)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Don't allow", role: .cancel) { decide(false) }.buttonStyle(.bordered)
                Button(yes) { decide(true) }.buttonStyle(.borderedProminent)
            }
        }
    }
}
