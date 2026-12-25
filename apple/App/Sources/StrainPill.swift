import ShedFFI
import SwiftUI

struct StrainPill: View {
    @Environment(Model.self) private var model
    @AppStorage("quietStrains") private var quiet = ""
    let open: () -> Void

    private var all: [Strain] { model.snapshot?.strains ?? [] }

    var body: some View {
        VStack(spacing: 6) {
            ForEach(strainsShown(quiet: quiet, strains: all, now: now()), id: \.id) { strain in
                Button(action: open) {
                    Label {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(strain.text).foregroundStyle(Tone.warn)
                            Text(strain.about).font(.caption).foregroundStyle(Tone.muted)
                        }
                    } icon: {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Tone.warn)
                    }
                    .font(.footnote)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .glassEffect(.regular, in: .rect(cornerRadius: 16))
                }
                .buttonStyle(.plain)
                .contextMenu {
                    Button("Hide until it is over") { hide(strain, 0) }
                    Button("Hide for an hour") { hide(strain, 3600) }
                    Button("Hide for a day") { hide(strain, 86400) }
                }
                .gesture(DragGesture(minimumDistance: 24).onEnded { if abs($0.translation.width) > 60 { hide(strain, 0) } })
                .accessibilityAction(named: "Hide") { hide(strain, 0) }
            }
        }
        .padding(.horizontal, 14)
        .onChange(of: all) { quiet = strainsStill(quiet: quiet, strains: all, now: now()) }
        .animation(.snappy, value: quiet)
    }

    private func hide(_ strain: Strain, _ secs: UInt64) {
        quiet = strainsHide(quiet: quiet, id: strain.id, until: secs == 0 ? 0 : now() + secs)
    }
}
