import ShedFFI
import SwiftUI

@main
struct ShedUIApp: App {
    @UIApplicationDelegateAdaptor(Pushes.self) private var pushes
    @State private var model = Model()
    @AppStorage("look") private var look = Look.system
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Group {
                if model.service == nil {
                    PairView()
                } else {
                    RootView()
                }
            }
            .modifier(TroubleAlert(level: 0))
            .modifier(NoticeBar())
            .environment(model)
            .tint(Tone.primary)
            .preferredColorScheme(look.scheme)
            .onChange(of: phase) {
                if phase == .active {
                    model.rest(false)
                    model.wake()
                    Pushes.follow()
                    Task {
                        await model.collect()
                        await model.tile()
                        await model.measure()
                    }
                }
                if phase == .background {
                    Alerts.plan()
                    model.rest(true)
                    model.keep()
                }
            }
        }
        .backgroundTask(.appRefresh(Alerts.look)) { await model.look() }
    }
}

struct NoticeBar: ViewModifier {
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.overlay(alignment: .top) {
            if let notice = model.notice {
                Text(notice)
                    .font(.footnote.weight(.medium))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(.regularMaterial, in: .capsule)
                    .padding(.top, 8)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .onTapGesture { model.notice = nil }
                    .task(id: notice) {
                        try? await Task.sleep(for: .seconds(4))
                        if !Task.isCancelled { model.notice = nil }
                    }
            }
        }
        .animation(.snappy, value: model.notice)
    }
}

struct TroubleAlert: ViewModifier {
    let level: Int
    @Environment(Model.self) private var model

    func body(content: Content) -> some View {
        content.alert("That did not work", isPresented: failed) {
            Button("OK") { model.trouble = nil }
        } message: {
            Text(model.trouble ?? "")
        }
    }

    private var failed: Binding<Bool> {
        Binding { model.trouble != nil && level == model.sheets } set: { if !$0 { model.trouble = nil } }
    }
}

struct SheetTrouble: ViewModifier {
    @Environment(Model.self) private var model
    @State private var level = -1

    func body(content: Content) -> some View {
        content
            .modifier(TroubleAlert(level: level))
            .modifier(NoticeBar())
            .onAppear {
                model.sheets += 1
                level = model.sheets
            }
            .onDisappear { model.sheets -= 1 }
    }
}
