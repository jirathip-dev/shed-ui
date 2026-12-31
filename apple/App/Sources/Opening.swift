import ShedFFI
import SwiftUI

struct HostMark: View {
    @Environment(Model.self) private var model

    var body: some View {
        let on = model.link == .online
        HStack(spacing: 6) {
            Circle().fill(on ? Tone.ok : Tone.faint).frame(width: 8, height: 8)
            UpTo(most: 180) { Text(model.snapshot?.host ?? model.service?.host ?? "").lineLimit(1) }
        }
        .font(.subheadline.weight(.medium))
        .foregroundStyle(on ? Tone.ok : Tone.muted)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .accessibilityElement(children: .combine)
        .accessibilityValue(on ? "Connected" : "Not connected")
    }
}

struct UpTo: SwiftUI.Layout {
    let most: CGFloat

    func sizeThatFits(proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let width = min(content.sizeThatFits(.unspecified).width, most)
        return CGSize(width: width, height: content.sizeThatFits(ProposedViewSize(width: width, height: nil)).height)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

struct AwayRow: View {
    @Environment(Model.self) private var model
    @Environment(\.dynamicTypeSize) private var size

    private var host: String { model.snapshot?.host ?? "Your computer" }

    var body: some View {
        if model.link == .offline {
            row("desktopcomputer", "\(host) cannot be reached", "Try again") {
                if let heard = model.heard {
                    TimelineView(.periodic(from: .now, by: 20)) { _ in Text("Shown as of \(moment(heard))") }
                }
            } act: {
                model.wake()
            }
        } else if model.link == .unpaired {
            row("lock", "No longer paired", "Pair again") { Text("\(host) does not know this device any more") } act: { model.disconnect() }
        }
    }

    private func moment(_ then: UInt64) -> String {
        let age = ago(now: now(), then: then)
        return age == "now" ? "just now" : "\(age) ago"
    }

    private func row(
        _ symbol: String, _ title: String, _ name: String, @ViewBuilder about: () -> some View, act: @escaping () -> Void
    ) -> some View {
        let layout = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 10)) : AnyLayout(HStackLayout(spacing: 12))
        return layout {
            Image(systemName: symbol).foregroundStyle(Tone.muted).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg)
                about().font(.caption).foregroundStyle(Tone.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button(name, action: act).buttonStyle(.bordered).controlSize(.small)
        }
        .padding(.vertical, 4)
    }
}

struct ControlRow: View {
    let thread: Thread
    @Environment(Model.self) private var model
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "binoculars.fill")
                .font(.system(size: 12))
                .foregroundStyle(Tone.info)
                .frame(width: 28, height: 28)
                .background(Tone.message, in: .rect(cornerRadius: 8))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                ViewThatFits(in: .horizontal) {
                    HStack {
                        name.lineLimit(1).fixedSize()
                        Spacer(minLength: 8)
                        count.fixedSize()
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        name
                        count
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                if [.needsYou, .failed].contains(threadStand(thread: thread).stand) {
                    StatusLabel(thread: thread).font(.caption.weight(.medium))
                    if let reason = threadReason(thread: thread, now: now()) {
                        Text(reason).font(.caption).foregroundStyle(Tone.fg.opacity(0.86)).lineLimit(size.isAccessibilitySize ? 4 : 2)
                    }
                }
            }
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var name: some View { Text(thread.title).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg) }

    private var count: some View {
        Text(model.need.text).font(.caption.weight(.medium)).foregroundStyle(model.need.count > 0 ? Tone.need : Tone.muted)
    }
}

struct FirstStepsView: View {
    let steps: FirstSteps
    let go: (Beginning) -> Void
    let page: (String) -> Void

    var body: some View {
        Section {
            ForEach(Array(steps.steps.enumerated()), id: \.offset) { at, step in
                Button { go(step.what) } label: { row(at + 1, step) }.disabled(step.progress == .later)
            }
        } header: {
            VStack(spacing: 4) {
                Text(steps.title).font(.title2.bold()).foregroundStyle(Tone.fg)
                Text(steps.about).font(.subheadline).foregroundStyle(Tone.muted)
            }
            .textCase(nil)
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 18)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
        } footer: {
            VStack(alignment: .leading, spacing: 2) {
                Text(steps.earlier)
                Button(steps.goOn) { page(steps.place) }.fontWeight(.semibold).frame(minHeight: 36)
            }
            .font(.footnote)
        }
    }

    private func row(_ number: Int, _ step: FirstStep) -> some View {
        HStack(spacing: 12) {
            Group {
                if step.progress == .done {
                    Image(systemName: "checkmark").foregroundStyle(Tone.ok).accessibilityLabel("Done")
                } else {
                    Text("\(number)").foregroundStyle(Tone.fg)
                }
            }
            .font(.footnote.weight(.semibold))
            .frame(minWidth: 26, minHeight: 26)
            .background(Tone.message, in: .circle)
            VStack(alignment: .leading, spacing: 2) {
                Text(step.name).font(.subheadline.weight(.medium)).foregroundStyle(Tone.fg)
                Text(step.about).font(.caption).foregroundStyle(Tone.muted)
            }
            Spacer(minLength: 8)
            if step.progress != .later {
                Image(systemName: "chevron.right").imageScale(.small).foregroundStyle(Tone.faint).accessibilityHidden(true)
            }
        }
        .padding(.vertical, 6)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

struct WarningBar: ViewModifier {
    let open: (String) -> Void
    @Environment(Model.self) private var model
    @AppStorage("warnings") private var seen = ""
    @Environment(\.scenePhase) private var phase
    @Environment(\.dynamicTypeSize) private var size
    @State private var shown: Warning?

    private var clear: Bool {
        let windows = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }
        return phase == .active && windows.allSatisfy { $0.rootViewController?.presentedViewController == nil }
    }

    private var seconds: Int { UIAccessibility.isVoiceOverRunning || size.isAccessibilitySize ? 20 : 6 }

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if let shown {
                    Button { leave { open(shown.place) } } label: { bar(shown) }
                        .buttonStyle(.plain)
                        .padding(.horizontal, 12)
                        .padding(.top, 4)
                        .transition(.move(edge: .top).combined(with: .opacity))
                        .gesture(DragGesture(minimumDistance: 12).onEnded { if $0.translation.height < -12 { leave {} } })
                        .accessibilityAction(named: "Hide") { leave {} }
                }
            }
            .animation(.snappy, value: shown)
            .onChange(of: model.snapshot?.warnings, initial: true) {
                if let shown, model.snapshot?.warnings.contains(where: { $0.id == shown.id }) != true { self.shown = nil }
                next()
            }
            .onChange(of: model.link) { if model.link == .online { next() } else { shown = nil } }
            .onChange(of: shown == nil) { next() }
            .task(id: shown?.id) {
                guard let shown else { return }
                var passed = 0
                while passed <= seconds {
                    if clear {
                        if passed == 0 { AccessibilityNotification.Announcement("\(shown.text). \(shown.about)").post() }
                        if passed == 2 { remember(shown) }
                        passed += 1
                    }
                    try? await Task.sleep(for: .seconds(1))
                    if Task.isCancelled { return }
                }
                self.shown = nil
            }
    }

    private func bar(_ warning: Warning) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(Tone.need)
            VStack(alignment: .leading, spacing: 2) {
                Text(warning.text).font(.subheadline.weight(.semibold)).foregroundStyle(Tone.fg)
                Text(warning.about).font(.caption).foregroundStyle(Tone.muted).lineLimit(size.isAccessibilitySize ? nil : 3)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").imageScale(.small).foregroundStyle(Tone.muted)
        }
        .padding(.horizontal, 15)
        .padding(.vertical, 12)
        .frame(maxWidth: 480)
        .modifier(Raised(round: 22))
        .contentShape(.rect(cornerRadius: 22))
        .accessibilityElement(children: .combine)
    }

    private func next() {
        guard model.link == .online, shown == nil else { return }
        shown = warningsFresh(seen: seen, warnings: model.snapshot?.warnings ?? []).first
    }

    private func remember(_ warning: Warning) {
        seen = warningsRemember(seen: seen, shown: [warning], all: model.snapshot?.warnings ?? [])
    }

    private func leave(_ then: () -> Void) {
        if let shown { remember(shown) }
        shown = nil
        then()
    }
}
