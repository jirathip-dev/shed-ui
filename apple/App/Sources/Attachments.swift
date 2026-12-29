import PhotosUI
import ShedFFI
import SwiftUI
import UniformTypeIdentifiers

struct Attached: Identifiable {
    let id = UUID()
    let name: String
    let picture: UIImage?
    var upload: String?
    var bytes: Data?

    var packed: Packed? { upload == nil ? bytes.map { Packed(name: name, bytes: $0) } : nil }
}

@Observable
final class Attachments {
    private(set) var items: [Attached] = []
    private var closed = false

    var ready: [String] { items.compactMap(\.upload) }
    var waiting: Bool { items.contains { $0.upload == nil && $0.bytes == nil } }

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
        let item = Attached(name: name, picture: isPicture(name: name) ? await Self.small(bytes) : nil)
        guard !closed else { return }
        items.append(item)
        if model.link != .online {
            if let at = items.firstIndex(where: { $0.id == item.id }) { items[at].bytes = bytes }
        } else if let upload = await model.upload(name: name, bytes: bytes) {
            if let at = items.firstIndex(where: { $0.id == item.id }) { items[at].upload = upload }
        } else {
            remove(item.id)
        }
    }

    func add(_ picks: [PhotosPickerItem], to model: Model) async {
        for (index, pick) in picks.enumerated() {
            guard let bytes = try? await pick.loadTransferable(type: Data.self) else {
                model.trouble = "That photo could not be read"
                continue
            }
            let kind = pick.supportedContentTypes.first
            if let kind, ["png", "jpeg", "gif", "webp"].contains(kind.preferredFilenameExtension ?? "") {
                await add(name: "Photo \(index + 1).\(kind.preferredFilenameExtension ?? "png")", bytes: bytes, to: model)
            } else if let jpeg = UIImage(data: bytes)?.jpegData(compressionQuality: 0.9) {
                await add(name: "Photo \(index + 1).jpg", bytes: jpeg, to: model)
            }
        }
    }

    func add(_ files: [URL], to model: Model) async {
        for file in files {
            let open = file.startAccessingSecurityScopedResource()
            defer { if open { file.stopAccessingSecurityScopedResource() } }
            do {
                try await add(name: file.lastPathComponent, bytes: Data(contentsOf: file), to: model)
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

struct AttachMenu: View {
    let attachments: Attachments
    @Environment(Model.self) private var model
    @State private var photos = false
    @State private var files = false
    @State private var camera = false
    @State private var picks: [PhotosPickerItem] = []

    var body: some View {
        Menu("Attach", systemImage: "plus") {
            Button("Photos", systemImage: "photo") { photos = true }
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
        .photosPicker(isPresented: $photos, selection: $picks, maxSelectionCount: 10, matching: .images)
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
                        HStack(spacing: 6) {
                            LookButton(upload: item.upload) {
                                HStack(spacing: 6) {
                                    if let picture = item.picture {
                                        Image(uiImage: picture).resizable().scaledToFill().frame(width: 30, height: 30).clipShape(.rect(cornerRadius: 6))
                                    } else {
                                        Image(systemName: "doc").foregroundStyle(Tone.muted)
                                    }
                                    Text(item.name).lineLimit(1).frame(maxWidth: 140)
                                }
                            }
                            if item.upload == nil, item.bytes == nil { ProgressView().controlSize(.mini) }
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
                    Label(name, systemImage: isPicture(name: name) ? "photo" : "doc")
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
