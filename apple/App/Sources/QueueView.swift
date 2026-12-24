import ShedFFI
import SwiftUI

enum Follow: String, CaseIterable {
    case steer, queue
}

struct QueueView: View {
    let conversation: Conversation
    let attachments: Attachments
    @Environment(Model.self) private var model

    private var id: String { conversation.thread.id }

    var body: some View {
        if !conversation.queued.isEmpty, !conversation.thread.status.busy {
            HStack {
                Text("Paused. These wait until you go on.").foregroundStyle(Tone.muted)
                Spacer()
                Button("Resume") { model.tell(.thread(.resume(thread: id))) }.fontWeight(.medium)
            }
            .font(.footnote)
            .padding(.horizontal, 10)
        }
        ForEach(Array(conversation.queued.enumerated()), id: \.offset) { index, text in
            let index = UInt32(index)
            HStack {
                Image(systemName: "clock").foregroundStyle(Tone.faint)
                Text(text.isEmpty ? "Attachments" : text).lineLimit(1)
                Spacer()
                Menu("Waiting message", systemImage: "ellipsis") {
                    Button("Send now", systemImage: "arrow.up") { model.tell(.thread(.hurry(thread: id, index: index))) }
                    Button("Edit", systemImage: "pencil") { edit(index) }.disabled(!draft.isEmpty || !attachments.items.isEmpty)
                    Button("Remove", systemImage: "xmark", role: .destructive) { model.tell(.thread(.unqueue(thread: id, index: index))) }
                }
                .labelStyle(Reachable())
                .padding(-10)
            }
            .font(.footnote)
            .padding(10)
            .background(Tone.message, in: .rect(cornerRadius: 12))
        }
    }

    private var draft: String { model.drafts[id] ?? "" }

    private func edit(_ index: UInt32) {
        Task {
            guard case let .prompt(text, files)? = await model.ask(.thread(.unqueue(thread: id, index: index))) else { return }
            model.drafts[id] = text + (draft.isEmpty ? "" : "\n\n\(draft)")
            attachments.restore(files.map { Attached(name: uploadName(upload: $0), picture: nil, upload: $0) })
        }
    }
}

extension Status {
    var busy: Bool { self != .idle && self != .failed }
}
