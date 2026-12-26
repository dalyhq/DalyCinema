import SwiftUI

/// Ряд, который переносится на следующую строку.
struct Wrap: Layout {
    var spacing: CGFloat
    /// Между строками; не сказано — столько же
    var line: CGFloat?
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { place(subviews, proposal.width ?? .infinity).size }
    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (v, p) in zip(subviews, place(subviews, b.width).at) { v.place(at: CGPoint(x: b.minX + p.x, y: b.minY + p.y), proposal: .unspecified) }
    }
    private func place(_ subviews: Subviews, _ width: CGFloat) -> (size: CGSize, at: [CGPoint]) {
        var at: [CGPoint] = [], x: CGFloat = 0, y: CGFloat = 0, row: CGFloat = 0, right: CGFloat = 0
        for v in subviews {
            let s = v.sizeThatFits(.unspecified)
            if x > 0, x + s.width > width { x = 0; y += row + (line ?? spacing); row = 0 }
            at.append(CGPoint(x: x, y: y))
            x += s.width + spacing
            row = max(row, s.height)
            right = max(right, x - spacing)
        }
        return (CGSize(width: right, height: y + row), at)
    }
}
