import ShedFFI
import SwiftUI

struct SlimInput<Choices: View, Send: View>: View {
    let name: String
    let hint: String
    @Binding var text: String
    let place: String?
    var commands: [Named] = []
    let attachments: Attachments
    let agent: String?
    let access: Access
    let dictation: Dictation
    @Binding var waiting: Bool
    let go: () -> Void
    @ViewBuilder let choices: Choices
    @ViewBuilder let send: Send
    @AppStorage("dictation") private var dictates = true

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            AttachmentStrip(attachments: attachments)
            if dictation.on { DictationBar(dictation: dictation) }
            HStack(alignment: .bottom, spacing: 4) {
                AttachMenu(attachments: attachments).foregroundStyle(Tone.muted)
                PromptField(name: name, label: hint, text: $text, place: place, commands: commands, attachments: attachments, lines: 1 ... 8)
                    .padding(.vertical, 7)
                Menu { choices } label: {
                    HStack(spacing: 2) {
                        AgentMark(agent: agent ?? "")
                        if access == .full { Image(systemName: "lock.open").font(.caption.weight(.medium)).foregroundStyle(Tone.fg) }
                        Image(systemName: "chevron.down").imageScale(.small).font(.caption2).foregroundStyle(Tone.faint)
                    }
                    .frame(minWidth: 36, minHeight: 36)
                    .contentShape(.rect)
                }
                .menuOrder(.fixed)
                .accessibilityLabel("Agent, model and access")
                .accessibilityValue(access == .full ? "Full access" : "Asks first")
                if dictates { Microphone(dictation: dictation, attachments: attachments, text: $text, waiting: $waiting, send: go) }
                send.padding(.leading, 2)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .modifier(Raised(round: 24))
    }
}

struct Microphone: View {
    let dictation: Dictation
    let attachments: Attachments
    @Binding var text: String
    @Binding var waiting: Bool
    let send: () -> Void
    @Environment(Model.self) private var model
    @AppStorage("language") private var language = ""
    @AppStorage("writes") private var writes = Writes.near

    var body: some View {
        Button(dictation.on ? "Stop and write it down" : "Dictate", systemImage: dictation.on ? "stop.circle" : "mic") {
            if dictation.on { dictation.stop() } else { dictate() }
        }
        .labelStyle(Reachable())
        .foregroundStyle(dictation.on ? Tone.bad : Tone.muted)
        .disabled(dictation.stage == .finishing)
        .onDisappear { dictation.cancel() }
    }

    private func dictate() {
        guard writes != .near else { return dictation.write(language: language, model: model, done: take) }
        let lost = Trouble.Offline(message: "The recording could not be sent")
        dictation.record { sound, trouble in
            guard let sound else { return take("", trouble) }
            if writes == .sound {
                let before = attachments.ready.count
                await attachments.add(name: "Dictation.wav", bytes: sound, to: model)
                return take("", attachments.ready.count > before ? nil : lost)
            }
            guard let upload = await model.upload(name: "Dictation.wav", bytes: sound) else { return take("", lost) }
            do {
                let answer = try await model.attempt(.write(.hear(upload: upload, language: language)))
                if case let .text(said) = answer { take(said, nil) }
            } catch {
                take("", error)
            }
        }
    }

    private func take(_ said: String, _ trouble: Error?) {
        if let trouble { model.trouble = model.message(trouble) }
        let before = text
        if !said.isEmpty { text += (text.isEmpty || text.last?.isWhitespace == true ? "" : " ") + said }
        if waiting, trouble == nil { send() } else if !said.isEmpty { tidy(said, after: before) }
        waiting = false
    }

    private func tidy(_ said: String, after before: String) {
        Task {
            guard case let .text(tidied)? = try? await model.attempt(.write(.tidy(text: said, before: before))), tidied != said,
                  let place = text.range(of: said, options: .backwards) else { return }
            text.replaceSubrange(place, with: tidied)
        }
    }
}
