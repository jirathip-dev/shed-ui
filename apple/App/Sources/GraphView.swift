import Charts
import ShedFFI
import SwiftUI

struct GraphView: View {
    let graph: Graph
    @State private var picked: Int?

    private var names: [String] { graph.series.map(\.name) }
    private var span: ClosedRange<Double> { -0.5 ... Double(max(1, graph.names.count)) - 0.5 }

    private func color(_ index: Int) -> Color {
        Tone.series.indices.contains(index) ? Tone.series[index] : Tone.faint
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(graph.title).font(.subheadline.weight(.medium))
            if graph.series.count > 1 { legend }
            chart.frame(height: 190)
            if let picked { facts(picked) }
        }
        .padding(14)
        .background(Tone.card, in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Tone.border))
        .contextMenu {
            Button("Copy as a table", systemImage: "tablecells") { UIPasteboard.general.string = chartTable(chart: graph) }
        }
    }

    private var legend: some View {
        HStack(spacing: 14) {
            ForEach(Array(names.enumerated()), id: \.offset) { index, name in
                HStack(spacing: 6) {
                    RoundedRectangle(cornerRadius: 2).fill(color(index)).frame(width: 10, height: graph.shape == .lines ? 2 : 10)
                    Text(name).lineLimit(1)
                }
            }
        }
        .font(.caption)
        .foregroundStyle(Tone.muted)
    }

    private var chart: some View {
        Charts.Chart {
            ForEach(Array(graph.series.enumerated()), id: \.offset) { index, series in
                ForEach(Array(series.points.enumerated()), id: \.offset) { at, spot in
                    if graph.shape == .lines {
                        LineMark(x: .value("Name", Double(at)), y: .value("Value", Double(spot.at)), series: .value("Series", index))
                            .foregroundStyle(color(index))
                            .lineStyle(StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                            .accessibilityLabel("\(graph.names[at]), \(series.name)")
                            .accessibilityValue(spot.label)
                    } else {
                        let share = 0.8 / Double(graph.series.count)
                        let left = Double(at) - 0.4 + share * Double(index)
                        RectangleMark(
                            xStart: .value("Name", left + share * 0.05), xEnd: .value("Name", left + share * 0.95),
                            yStart: .value("Zero", Double(graph.zero)), yEnd: .value("Value", Double(spot.at))
                        )
                        .foregroundStyle(color(index))
                        .cornerRadius(3)
                        .accessibilityLabel("\(graph.names[at]), \(series.name)")
                        .accessibilityValue(spot.label)
                    }
                }
            }
            if let picked {
                RuleMark(x: .value("Name", Double(picked))).foregroundStyle(Tone.border)
            }
        }
        .chartXScale(domain: span)
        .chartYScale(domain: 0 ... 10000)
        .chartXSelection(value: Binding(get: { picked.map(Double.init) }, set: { pick($0) }))
        .chartXAxis {
            AxisMarks(values: graph.named.map(Double.init)) { mark in
                AxisValueLabel(centered: false) {
                    if let at = mark.as(Double.self).map({ Int($0) }), graph.names.indices.contains(at) {
                        Text(graph.names[at]).lineLimit(1)
                    }
                }
            }
        }
        .chartYAxis {
            AxisMarks(position: .leading, values: graph.marks.map { Double($0.at) }) { mark in
                AxisGridLine().foregroundStyle(Tone.border)
                AxisValueLabel { if graph.marks.indices.contains(mark.index) { Text(graph.marks[mark.index].label) } }
            }
        }
    }

    private func pick(_ place: Double?) {
        guard let place else { return }
        let at = Int(place.rounded())
        if graph.names.indices.contains(at) { picked = at }
    }

    private func facts(_ at: Int) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(graph.names[at]).fontWeight(.medium)
            ForEach(Array(graph.series.enumerated()), id: \.offset) { _, series in
                Text(graph.series.count > 1 ? "\(series.name): \(series.points[at].label)" : series.points[at].label)
            }
        }
        .font(.caption)
        .foregroundStyle(Tone.muted)
    }
}
