import AVFoundation
import PhotosUI
import ShedFFI
import SwiftUI
import UniformTypeIdentifiers

struct Attached: Identifiable {
    let id = UUID()
    let name: String
    var picture: UIImage?
    var upload: String?
    var holds: Holds?

    enum Holds {
        case bytes(Data), film(Film)

        var contents: Contents {
            switch self {
            case let .bytes(bytes): .bytes(bytes: bytes)
            case let .film(film): .at(path: film.file.path(percentEncoded: false))
            }
        }
    }

    var waits: Bool { upload == nil && holds == nil }
    var packed: Packed? { upload == nil ? holds.map { Packed(name: name, contents: $0.contents) } : nil }
}

@Observable
final class Attachments {
    private(set) var items: [Attached] = []
    private var closed = false

    var ready: [String] { items.compactMap(\.upload) }
    var waiting: Bool { items.contains(where: \.waits) }

    func remove(_ id: UUID) {
        items.removeAll { $0.id == id }
    }

    func close() { (closed, items) = (true, []) }

    func take() -> [Attached] {
        defer { items = [] }
        return items
    }

    func restore(_ old: [Attached]) {
        items = old + items
    }

    func add(name: String, bytes: Data, to model: Model) async {
        guard let item = place(name) else { return }
        await fill(item, bytes, to: model)
    }

    private func place(_ name: String) -> Attached? {
        guard !closed else { return nil }
        let item = Attached(name: name)
        items.append(item)
        return item
    }

    private func fill(_ item: Attached, _ bytes: Data, to model: Model) async {
        if isPicture(name: item.name), let small = await Self.small(bytes) { change(item.id) { $0.picture = small } }
        await send(item, .bytes(bytes), to: model)
    }

    private func send(_ item: Attached, _ holds: Attached.Holds, to model: Model) async {
        guard items.contains(where: { $0.id == item.id }) else { return }
        guard model.link == .online else { return change(item.id) { $0.holds = holds } }
        do {
            let upload = try await model.upload(name: item.name, contents: holds.contents)
            change(item.id) { $0.upload = upload }
        } catch Trouble.Offline {
            change(item.id) { $0.holds = holds }
        } catch {
            model.trouble = model.message(error)
            remove(item.id)
        }
    }

    private func change(_ id: UUID, _ how: (inout Attached) -> Void) {
        if let at = items.firstIndex(where: { $0.id == id }) { how(&items[at]) }
    }

    func add(_ picks: [PhotosPickerItem], to model: Model) async {
        let placed = picks.enumerated().compactMap { index, pick in
            let film = Film.ending(pick.supportedContentTypes)
            return place(film.map { "Video \(index + 1).\($0)" } ?? "Photo \(index + 1).\(Self.plain(pick) ?? "jpg")").map { (pick, $0, film != nil) }
        }
        for (pick, item, film) in placed where items.contains(where: { $0.id == item.id }) {
            do {
                if film { try await load(pick, film: item, to: model) } else { try await load(pick, photo: item, to: model) }
            } catch {
                model.trouble = "\(item.name) could not be read. \(error.localizedDescription)"
                remove(item.id)
            }
        }
    }

    private static func plain(_ pick: PhotosPickerItem) -> String? {
        let ending = pick.supportedContentTypes.first?.preferredFilenameExtension
        return ending.flatMap { ["png", "jpeg", "gif", "webp"].contains($0) ? $0 : nil }
    }

    private func load(_ pick: PhotosPickerItem, photo item: Attached, to model: Model) async throws {
        guard let bytes = try await pick.loadTransferable(type: Data.self) else { throw CocoaError(.fileReadUnknown) }
        if Self.plain(pick) != nil { return await fill(item, bytes, to: model) }
        guard let jpeg = UIImage(data: bytes)?.jpegData(compressionQuality: 0.9) else { throw CocoaError(.fileReadCorruptFile) }
        await fill(item, jpeg, to: model)
    }

    private func load(_ pick: PhotosPickerItem, film item: Attached, to model: Model) async throws {
        guard let film = try await pick.loadTransferable(type: Film.self) else { throw CocoaError(.fileReadUnknown) }
        if let why = try tooLarge(name: item.name, bytes: film.size()) {
            model.trouble = why
            return remove(item.id)
        }
        await fill(item, film, to: model)
    }

    private func fill(_ item: Attached, _ film: Film, to model: Model) async {
        if isVideo(name: item.name), let picture = await film.picture() { change(item.id) { $0.picture = picture } }
        await send(item, .film(film), to: model)
    }

    func add(_ files: [URL], to model: Model) async {
        for file in files {
            let open = file.startAccessingSecurityScopedResource()
            defer { if open { file.stopAccessingSecurityScopedResource() } }
            do {
                let about = try file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
                guard about.isRegularFile == true else {
                    model.trouble = "\(file.lastPathComponent) is a folder and cannot be sent. Compress it first."
                    continue
                }
                if let why = tooLarge(name: file.lastPathComponent, bytes: UInt64(about.fileSize ?? 0)) {
                    model.trouble = why
                    continue
                }
                if isPicture(name: file.lastPathComponent) {
                    try await add(name: file.lastPathComponent, bytes: Data(contentsOf: file), to: model)
                } else {
                    let own = try Film(copy: file)
                    if let item = place(file.lastPathComponent) { await fill(item, own, to: model) }
                }
            } catch {
                model.trouble = error.localizedDescription
            }
        }
    }

    func paste(to model: Model) async {
        if let bytes = UIPasteboard.general.image?.pngData() {
            await add(name: "Pasted.png", bytes: bytes, to: model)
        }
    }

    static func small(_ bytes: Data) async -> UIImage? {
        await UIImage(data: bytes)?.byPreparingThumbnail(ofSize: CGSize(width: 120, height: 120))
    }
}

/// A video, or another file that is not a picture, in a file of its own. The file goes when nothing needs it any more.
nonisolated final class Film: Transferable, Sendable {
    let file: URL

    init(copy given: URL) throws {
        file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).\(given.pathExtension)")
        try FileManager.default.copyItem(at: given, to: file)
    }

    deinit { try? FileManager.default.removeItem(at: file) }

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { try Film(copy: $0.file) }
    }

    static func ending(_ kinds: [UTType]) -> String? {
        guard !kinds.contains(where: { $0.conforms(to: .image) || $0.conforms(to: .livePhoto) }) else { return nil }
        return kinds.first { $0.conforms(to: .movie) }.map { $0.preferredFilenameExtension ?? "mov" }
    }

    func size() throws -> UInt64 { try UInt64(file.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0) }

    func picture() async -> UIImage? {
        let maker = AVAssetImageGenerator(asset: AVURLAsset(url: file))
        (maker.appliesPreferredTrackTransform, maker.maximumSize) = (true, CGSize(width: 120, height: 120))
        return (try? await maker.image(at: .zero).image).map { UIImage(cgImage: $0) }
    }
}

struct AttachMenu: View {
    let attachments: Attachments
    @Environment(Model.self) private var model
    @State private var photos = false
    @State private var files = false
    @State private var camera = false
    @State private var picks: [PhotosPickerItem] = []

    var body: some View {
        Menu("Attach", systemImage: "plus") {
            Button("Photos and videos", systemImage: "photo") { photos = true }
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                Button("Camera", systemImage: "camera") { camera = true }
            }
            Button("Files", systemImage: "folder") { files = true }
            Button("Paste picture", systemImage: "doc.on.clipboard") { Task { await attachments.paste(to: model) } }
        }
        .labelStyle(Reachable())
        .fullScreenCover(isPresented: $camera) {
            CameraView { jpeg in Task { await attachments.add(name: "Photo.jpg", bytes: jpeg, to: model) } }.ignoresSafeArea()
        }
        .photosPicker(isPresented: $photos, selection: $picks, maxSelectionCount: 10, matching: .any(of: [.images, .videos]), preferredItemEncoding: .current)
        .onChange(of: picks) {
            guard !picks.isEmpty else { return }
            let chosen = picks
            picks = []
            Task { await attachments.add(chosen, to: model) }
        }
        .fileImporter(isPresented: $files, allowedContentTypes: [.item], allowsMultipleSelection: true) { found in
            if case let .success(urls) = found { Task { await attachments.add(urls, to: model) } }
        }
    }
}

struct CameraView: UIViewControllerRepresentable {
    let taken: (Data) -> Void
    @Environment(\.dismiss) private var dismiss

    func makeCoordinator() -> Coordinator {
        Coordinator(taken: taken, done: { dismiss() })
    }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_: UIImagePickerController, context _: Context) {}

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let taken: (Data) -> Void
        let done: () -> Void

        init(taken: @escaping (Data) -> Void, done: @escaping () -> Void) {
            (self.taken, self.done) = (taken, done)
        }

        func imagePickerController(_: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            if let jpeg = (info[.originalImage] as? UIImage)?.jpegData(compressionQuality: 0.9) { taken(jpeg) }
            done()
        }

        func imagePickerControllerDidCancel(_: UIImagePickerController) {
            done()
        }
    }
}

struct AttachmentStrip: View {
    let attachments: Attachments

    var body: some View {
        if !attachments.items.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(attachments.items) { item in
                        let film = isVideo(name: item.name)
                        HStack(spacing: 6) {
                            LookButton(upload: item.upload) {
                                HStack(spacing: 6) {
                                    if let picture = item.picture {
                                        Image(uiImage: picture).resizable().scaledToFill().frame(width: 30, height: 30).clipShape(.rect(cornerRadius: 6))
                                    }
                                    if item.picture == nil || film { Image(systemName: film ? "video" : "doc").foregroundStyle(Tone.muted) }
                                    Text(item.name).lineLimit(1).frame(maxWidth: 140)
                                }
                            }
                            if item.waits {
                                ProgressView().controlSize(.mini)
                                if film { Text("Uploading").foregroundStyle(Tone.muted) }
                            }
                            Button("Remove \(item.name)", systemImage: "xmark") { attachments.remove(item.id) }.labelStyle(.iconOnly)
                        }
                        .font(.caption)
                        .padding(6)
                        .background(Tone.message, in: .rect(cornerRadius: 10))
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
    }
}

struct SentFile: View {
    let upload: String
    @Environment(Model.self) private var model
    @State private var picture: UIImage?
    @State private var large = false

    var body: some View {
        let name = uploadName(upload: upload)
        Group {
            if let picture {
                Button { large = true } label: {
                    Image(uiImage: picture).resizable().scaledToFit().frame(maxWidth: 220, maxHeight: 200).clipShape(.rect(cornerRadius: 12))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(name)
            } else {
                LookButton(upload: upload) {
                    Label(name, systemImage: isPicture(name: name) ? "photo" : isVideo(name: name) ? "video" : "doc")
                        .font(.caption)
                        .padding(8)
                        .overlay { RoundedRectangle(cornerRadius: 10).stroke(Tone.border) }
                }
            }
        }
        .task(id: upload) {
            if isPicture(name: name), let bytes = await model.download(upload) { picture = UIImage(data: bytes) }
        }
        .fullScreenCover(isPresented: $large) {
            if let picture { PictureView(name: name, picture: picture) }
        }
    }
}

struct ShownPicture: View {
    let path: String
    let name: String
    @Environment(Model.self) private var model
    @State private var picture: UIImage?
    @State private var large = false

    var body: some View {
        let title = name.isEmpty ? uploadName(upload: path) : name
        Group {
            if let picture {
                Button { large = true } label: {
                    Image(uiImage: picture).resizable().scaledToFit()
                        .frame(maxWidth: picture.size.width, maxHeight: 420)
                        .clipShape(.rect(cornerRadius: 10))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(title)
            } else {
                Label(title, systemImage: "photo").font(.footnote).foregroundStyle(Tone.muted)
            }
        }
        .task(id: path) { picture = await model.picture(path).flatMap(UIImage.init(data:)) }
        .fullScreenCover(isPresented: $large) {
            if let picture { PictureView(name: title, picture: picture) }
        }
    }
}

struct PictureView: View {
    let name: String
    let picture: UIImage
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ZoomView(picture: picture)
                .background(Tone.bg)
                .navigationTitle(name)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                    ToolbarItem(placement: .topBarTrailing) {
                        ShareLink(item: Image(uiImage: picture), preview: SharePreview(name, image: Image(uiImage: picture)))
                    }
                }
        }
    }
}

struct ZoomView: View {
    let picture: UIImage
    @State private var scale = 1.0
    @GestureState private var pinch = 1.0

    var body: some View {
        GeometryReader { room in
            ScrollView([.horizontal, .vertical]) {
                Image(uiImage: picture)
                    .resizable()
                    .scaledToFit()
                    .frame(width: room.size.width * scale * pinch, height: room.size.height * scale * pinch)
            }
            .defaultScrollAnchor(.center)
            .gesture(
                MagnifyGesture()
                    .updating($pinch) { value, now, _ in now = value.magnification }
                    .onEnded { scale = min(8, max(1, scale * $0.magnification)) }
            )
            .onTapGesture(count: 2) { withAnimation { scale = scale > 1 ? 1 : 3 } }
        }
    }
}
