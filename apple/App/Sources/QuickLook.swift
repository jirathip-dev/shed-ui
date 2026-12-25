import QuickLook
import ShedFFI
import SwiftUI

func shelved(_ name: String, _ bytes: Data) -> URL? {
    let folder = FileManager.default.temporaryDirectory.appending(path: "looks/" + UUID().uuidString)
    let file = folder.appending(path: uploadName(upload: name))
    do {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try bytes.write(to: file, options: .completeFileProtection)
        return file
    } catch {
        return nil
    }
}

func forget(_ file: URL?) {
    if let file { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
}

struct LookView: UIViewControllerRepresentable {
    let file: URL

    func makeCoordinator() -> Coordinator { Coordinator(file: file) }

    func makeUIViewController(context: Context) -> QLPreviewController {
        let view = QLPreviewController()
        view.dataSource = context.coordinator
        return view
    }

    func updateUIViewController(_ view: QLPreviewController, context: Context) {
        guard context.coordinator.file != file else { return }
        context.coordinator.file = file
        view.reloadData()
    }

    final class Coordinator: NSObject, QLPreviewControllerDataSource {
        var file: URL

        init(file: URL) {
            self.file = file
        }

        func numberOfPreviewItems(in _: QLPreviewController) -> Int { 1 }

        func previewController(_: QLPreviewController, previewItemAt _: Int) -> QLPreviewItem { file as NSURL }
    }
}

struct LookButton<Face: View>: View {
    let upload: String?
    @ViewBuilder let face: Face
    @Environment(Model.self) private var model
    @State private var file: URL?
    @State private var loading = false

    var body: some View {
        Button { Task { await look() } } label: {
            face.opacity(loading ? 0.5 : 1)
        }
        .buttonStyle(.plain)
        .disabled(upload == nil || loading)
        .quickLookPreview($file)
        .onChange(of: file) { old, _ in forget(old) }
    }

    private func look() async {
        guard let upload else { return }
        loading = true
        defer { loading = false }
        if let bytes = await model.download(upload), let kept = shelved(upload, bytes) {
            file = kept
        } else {
            model.trouble = "This file could not be read"
        }
    }
}
