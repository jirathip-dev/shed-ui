import ActivityKit
import SwiftUI
import WidgetKit

struct EffortWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: Effort.self) { context in
            VStack(alignment: .leading, spacing: 10) {
                ForEach(context.state.lines) { LineRow(line: $0, stale: context.isStale) }
                if context.state.more > 0 { Text("\(context.state.more) more").font(.caption2).foregroundStyle(.secondary) }
                if context.isStale { Text("Open shed-ui for the latest").font(.caption2).foregroundStyle(.secondary) }
            }
            .padding(14)
            .widgetURL(context.state.lines.first?.link)
        } dynamicIsland: { context in
            let first = context.state.lines.first
            let state = first?.state ?? .quiet
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(spacing: 8) { ForEach(context.state.lines) { LineRow(line: $0, stale: context.isStale) } }
                }
            } compactLeading: {
                Image(systemName: state.symbol).foregroundStyle(state.tone).accessibilityLabel(state.name)
            } compactTrailing: {
                Text("\(context.state.lines.count + context.state.more)").monospacedDigit()
            } minimal: {
                Image(systemName: state.symbol).foregroundStyle(state.tone).accessibilityLabel(state.name)
            }
            .widgetURL(first?.link)
        }
    }
}
