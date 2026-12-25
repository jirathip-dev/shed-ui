import ShedFFI
import SwiftUI

struct GlassCard: View {
    let name: String
    let open: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Label(name, systemImage: "eye").lineLimit(1).truncationMode(.middle)
            Spacer(minLength: 0)
            Button("Watch", action: open).fontWeight(.medium)
        }
        .font(.footnote)
        .padding(10)
        .background(Tone.primary.opacity(0.09), in: .rect(cornerRadius: 12))
    }
}

struct GlassView: View {
    let thread: String
    let open: (String) -> Void
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var all: [ShedFFI.Glass] = []
    @State private var shown: String?
    @State private var picture: UIImage?
    @State private var typed = ""
    @State private var last: Task<Void, Never>?

    var body: some View {
        NavigationStack {
            Group {
                if let picture, glass != nil {
                    screen(picture)
                } else {
                    ContentUnavailableView {
                        Label("Nothing is open", systemImage: "eye")
                    } description: {
                        Text("A simulator, a phone or a page of the agent appears here.")
                    } actions: {
                        Button("Open a device") { open("phones/\(thread)") }
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Tone.bg)
            .safeAreaInset(edge: .bottom, spacing: 0) { if glass != nil { writing } }
            .navigationTitle(glass?.about ?? "Live")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", role: .close) { dismiss() } }
                ToolbarItem(placement: .topBarTrailing) { if let glass { tools(glass) } }
            }
        }
        .interactiveDismissDisabled()
        .task(id: shown) { await watch() }
    }

    private var glass: ShedFFI.Glass? { all.first { $0.id == shown } }

    private func screen(_ picture: UIImage) -> some View {
        Image(uiImage: picture)
            .resizable()
            .aspectRatio(contentMode: .fit)
            .overlay {
                GeometryReader { room in
                    Color.clear.contentShape(.rect).gesture(hand(room.size))
                }
            }
            .accessibilityLabel("Live picture")
    }

    private func hand(_ size: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0).onEnded { move in
            let part = { (at: CGPoint) in
                (glassPart(at: Float(at.x), size: Float(size.width)), glassPart(at: Float(at.y), size: Float(size.height)))
            }
            let (from, to) = (part(move.startLocation), part(move.location))
            let still = hypot(move.translation.width, move.translation.height) < 8
            touch(still ? .tap(x: from.0, y: from.1) : .drag(x: from.0, y: from.1, toX: to.0, toY: to.1))
        }
    }

    private var writing: some View {
        HStack(spacing: 12) {
            TextField("Write into it", text: $typed)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.send)
                .onSubmit(write)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Tone.message, in: .rect(cornerRadius: 10))
            Button("Delete", systemImage: "delete.left") { touch(.press(key: "backspace")) }
            Button("Enter", systemImage: "return") { touch(.press(key: "enter")) }
        }
        .labelStyle(.iconOnly)
        .padding(12)
        .background(Tone.bg)
    }

    private func tools(_ glass: ShedFFI.Glass) -> some View {
        Menu("More", systemImage: "ellipsis") {
            ForEach(glass.buttons, id: \.self) { name in
                Button(name.prefix(1).uppercased() + name.dropFirst()) { touch(.press(key: name)) }
            }
            ForEach(all.filter { $0.id != glass.id }, id: \.id) { other in
                Button(other.name) { shown = other.id }
            }
            if let place = glass.place {
                Button("Settings of the device", systemImage: "gearshape") { open(place) }
            }
            Divider()
            Button("Close it", systemImage: "xmark", role: .destructive) {
                model.tell(.glass(.close(id: glass.id)))
                shown = nil
            }
        }
    }

    private func write() {
        guard !typed.isEmpty else { return }
        touch(.write(text: typed))
        typed = ""
    }

    private func touch(_ how: ShedFFI.Touch) {
        guard let shown else { return }
        last = Task { [last] in
            await last?.value
            _ = await model.ask(.glass(.touch(id: shown, how: how)))
        }
    }

    private func list() async {
        if case let .glasses(found) = await model.ask(.glass(.list(thread: thread))) { all = found }
    }

    private func watch() async {
        var mark = ""
        if shown != nil { await list() }
        while !Task.isCancelled {
            guard let shown else {
                await list()
                if let first = all.first { shown = first.id } else { try? await Task.sleep(for: .seconds(1)) }
                continue
            }
            do {
                guard let seen = try await model.glass(shown, after: mark) else { continue }
                mark = seen.mark
                if let new = UIImage(data: seen.bytes) { picture = await new.byPreparingForDisplay() ?? new }
            } catch {
                guard !Task.isCancelled else { return }
                (all, picture, self.shown) = ([], nil, nil)
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}
