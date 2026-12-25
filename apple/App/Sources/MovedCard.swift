import ShedFFI
import SwiftUI

struct MovedCard: View {
    let moved: Moved
    let open: () -> Void
    let more: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label("This thread goes on on \(moved.name)", systemImage: "desktopcomputer")
            HStack(spacing: 14) {
                Button("Open it there", action: open).fontWeight(.medium)
                Button("More", action: more)
            }
        }
        .font(.footnote)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(Tone.primary.opacity(0.09), in: .rect(cornerRadius: 12))
    }
}
