import ShedFFI
import SwiftUI
import WebKit

struct StayHere: WebPage.NavigationDeciding {
    let open: (URL) -> Void

    func decidePolicy(for action: WebPage.NavigationAction, preferences _: inout WebPage.NavigationPreferences) async -> WKNavigationActionPolicy {
        guard let url = action.request.url, url.scheme != "about" else { return .allow }
        if action.target?.isMainFrame == false, action.navigationType != .linkActivated { return .allow }
        if action.navigationType == .linkActivated, url.scheme == "https" { open(url) }
        return .cancel
    }
}

struct SketchView: View {
    let sketch: Sketch
    @Environment(Model.self) private var model
    @State private var html: String?
    @State private var gone = false
    @State private var whole = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(sketch.title).font(.subheadline.weight(.medium)).lineLimit(1)
                Spacer()
                Button("Full screen", systemImage: "arrow.up.left.and.arrow.down.right") { whole = true }
                    .labelStyle(.iconOnly)
                    .disabled(html == nil)
            }
            if let html {
                PaperView(html: html, inline: true)
            } else if gone {
                Text("This page could not be loaded").font(.footnote).foregroundStyle(Tone.muted)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .padding(12)
        .background(Tone.card, in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Tone.border))
        .task(id: sketch.file) {
            html = await model.download(sketch.file).map { String(decoding: $0, as: UTF8.self) }
            gone = html == nil
        }
        .sheet(isPresented: $whole) {
            if let html { whole(html) }
        }
    }

    private func whole(_ html: String) -> some View {
        NavigationStack {
            PaperView(html: html, inline: false)
                .navigationTitle(sketch.title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { whole = false } }
        }
    }
}

struct PaperView: View {
    let html: String
    let inline: Bool
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL
    @State private var page: WebPage?
    @State private var high: CGFloat = 200

    var body: some View {
        Group {
            if let page { WebView(page) } else { Color.clear }
        }
        .scrollDisabled(inline)
        .frame(height: inline ? high : nil)
        .clipShape(.rect(cornerRadius: inline ? 8 : 0))
        .task(id: scheme) { await show() }
    }

    private func show() async {
        var configuration = WebPage.Configuration()
        configuration.websiteDataStore = .nonPersistent()
        let made = WebPage(configuration: configuration, navigationDecider: StayHere { openURL($0) })
        made.load(html: sketchDocument(html: html, dark: scheme == .dark), baseURL: URL(string: "about:blank")!)
        page = made
        while inline, !Task.isCancelled {
            if let text = try? await made.callJavaScript("return \(sketchHigh())") as? String, let found = Double(text), found > 0 {
                high = min(found, 2400)
            }
            try? await Task.sleep(for: .milliseconds(500))
        }
    }
}
