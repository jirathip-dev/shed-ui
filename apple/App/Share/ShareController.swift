import SwiftUI
import UIKit
import UniformTypeIdentifiers

final class ShareController: UIViewController {
    private let parcel = Parcel()

    override func viewDidLoad() {
        super.viewDidLoad()
        let view = ShareView(parcel: parcel) { [weak self] in
            self?.extensionContext?.completeRequest(returningItems: nil)
        } cancel: { [weak self] in
            self?.extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
        }
        let host = UIHostingController(rootView: view)
        addChild(host)
        host.view.frame = self.view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.view.addSubview(host.view)
        host.didMove(toParent: self)
        let items = extensionContext?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
        Task { await parcel.open(items) }
    }
}

@Observable
final class Parcel {
    struct Piece: Identifiable {
        let id = UUID()
        let name: String
        let place: URL
    }

    var text = ""
    var pieces: [Piece] = []
    private(set) var reading = true
    private(set) var missed = 0
    private let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)

    func open(_ items: [NSExtensionItem]) async {
        var words = items.compactMap { $0.attributedContentText?.string }.filter { !$0.isEmpty }
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            if let word = await word(of: provider) {
                if !words.contains(word) { words.append(word) }
            } else if let piece = await piece(of: provider) {
                pieces.append(piece)
            } else {
                missed += 1
            }
        }
        text = words.joined(separator: "\n")
        reading = false
    }

    func leave(for thread: String?) throws {
        try Given.leave(text, for: thread, files: pieces.map { ($0.name, $0.place) })
        try? FileManager.default.removeItem(at: folder)
    }

    private func word(of provider: NSItemProvider) async -> String? {
        if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) { return nil }
        if provider.canLoadObject(ofClass: URL.self) {
            return await withCheckedContinuation { done in
                _ = provider.loadObject(ofClass: URL.self) { @Sendable url, _ in done.resume(returning: url?.absoluteString) }
            }
        }
        guard provider.canLoadObject(ofClass: String.self), provider.suggestedName == nil else { return nil }
        return await withCheckedContinuation { done in
            _ = provider.loadObject(ofClass: String.self) { @Sendable text, _ in done.resume(returning: text) }
        }
    }

    private func piece(of provider: NSItemProvider) async -> Piece? {
        let picture = provider.registeredTypeIdentifiers.first { UTType($0)?.conforms(to: .image) == true }
        guard let kind = picture ?? provider.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) == true }) else {
            return nil
        }
        let place = folder.appending(path: "\(pieces.count)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let ending = UTType(kind)?.preferredFilenameExtension
        let wanted = provider.suggestedName
        let found: String? = await withCheckedContinuation { done in
            provider.loadFileRepresentation(forTypeIdentifier: kind) { @Sendable url, _ in
                guard let url, (try? FileManager.default.copyItem(at: url, to: place)) != nil else { return done.resume(returning: nil) }
                done.resume(returning: url.lastPathComponent)
            }
        }
        guard let found else { return nil }
        let name = wanted.map { $0.contains(".") || ending == nil ? $0 : "\($0).\(ending ?? "")" } ?? found
        return Piece(name: name, place: place)
    }
}

struct ShareView: View {
    @Bindable var parcel: Parcel
    let done: () -> Void
    let cancel: () -> Void
    @State private var thread: String?
    @State private var trouble: String?
    private let glance = Glance.load()

    private var empty: Bool {
        parcel.pieces.isEmpty && parcel.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        NavigationStack {
            Form {
                if glance == nil {
                    Text("Open shed-ui and pair it with your computer first.").foregroundStyle(Tone.muted)
                }
                Section {
                    TextField("Message", text: $parcel.text, axis: .vertical).lineLimit(3 ... 10)
                    ForEach(parcel.pieces) { Label($0.name, systemImage: "doc") }
                        .onDelete { parcel.pieces.remove(atOffsets: $0) }
                    if parcel.reading { ProgressView() }
                } footer: {
                    if parcel.missed > 0 { Text("\(parcel.missed) could not be read and stay behind.") }
                }
                Section {
                    Picker("Send to", selection: $thread) {
                        Text("New thread").tag(String?.none)
                        ForEach(glance?.lines ?? []) { Text($0.title).tag(String?.some($0.id)) }
                    }
                    .pickerStyle(.navigationLink)
                } footer: {
                    Text(thread == nil ? "Open shed-ui to choose the project and start it." : "It goes out the next time shed-ui is open.")
                }
            }
            .navigationTitle("shed-ui")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", role: .cancel, action: cancel) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Send", action: send).disabled(parcel.reading || empty || glance == nil)
                }
            }
            .alert("That did not work", isPresented: Binding { trouble != nil } set: { if !$0 { trouble = nil } }) {
                Button("OK") {}
            } message: {
                Text(trouble ?? "")
            }
        }
        .tint(Tone.primary)
    }

    private func send() {
        do {
            try parcel.leave(for: thread)
            done()
        } catch {
            trouble = error.localizedDescription
        }
    }
}
