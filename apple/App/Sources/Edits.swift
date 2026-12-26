import ShedFFI

extension Model {
    /// The edit of a file that is not saved yet, when there is one.
    func unsaved(thread: String, path: String) -> Edit? { edits[[thread, path]] }

    func edit(thread: String, path: String, text: String) -> Edit {
        unsaved(thread: thread, path: path) ?? Edit(text)
    }

    /// Save an edit. It is kept until the service has it, also when its view is gone.
    func save(_ edit: Edit, thread: String, path: String) async {
        guard !edit.saved else { return forget(edit, at: [thread, path]) }
        guard edit.theirs == nil else { return }
        edits[[thread, path]] = edit
        do {
            try await edit.save { was, text in
                do {
                    _ = try await attempt(.files(.save(thread: thread, path: path, was: was, text: text)))
                    return .saved
                } catch {
                    guard case let .text(now)? = try? await attempt(.files(.read(thread: thread, path: path))), now != was else { throw error }
                    return .changed(now)
                }
            }
            await refreshGit()
        } catch {
            trouble = message(error)
        }
        if edit.saved { forget(edit, at: [thread, path]) }
    }

    private func forget(_ edit: Edit, at place: [String]) {
        if edits[place] === edit { edits[place] = nil }
    }
}
