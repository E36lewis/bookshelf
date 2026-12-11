import SwiftUI
import BookshelfKit

struct SourceMarkerView: View {
    let marker: SourceMarker
    var onInk = false

    var body: some View {
        switch marker {
        case .dot:
            Circle()
                .fill(onInk ? Palette.card : Palette.ink)
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)
        case .square:
            RoundedRectangle(cornerRadius: 1)
                .fill(Palette.markerBlue)
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)
        case .outline:
            Circle()
                .strokeBorder(onInk ? Palette.card : Color.quietText, lineWidth: 1.5)
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)
        case .hidden:
            EmptyView()
        }
    }
}

private struct PillChrome: ViewModifier {
    var filled = false

    func body(content: Content) -> some View {
        content
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(filled ? Palette.card : Palette.ink)
            .lineLimit(1)
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(Capsule().fill(filled ? Palette.ink : Palette.card))
            .overlay(Capsule().strokeBorder(filled ? Palette.ink : Palette.edge, lineWidth: 1))
            .fixedSize()
    }
}

struct SourcePill: View {
    let text: String
    let marker: SourceMarker

    var body: some View {
        HStack(spacing: 6) {
            SourceMarkerView(marker: marker)
            Text(text)
        }
        .modifier(PillChrome())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
        .accessibilityAddTraits(.isStaticText)
    }
}

struct EditedPill: View {
    let text: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "pencil")
                .imageScale(.small)
                .accessibilityHidden(true)
            Text(text)
        }
        .modifier(PillChrome(filled: true))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
        .accessibilityAddTraits(.isStaticText)
    }
}

struct EditedBadge: View {
    let text: String

    var body: some View {
        Image(systemName: "pencil")
            .font(.system(size: 10, weight: .bold))
            .foregroundStyle(Palette.card)
            .frame(width: 22, height: 22)
            .background(Circle().fill(Palette.ink))
            .help(text)
            .accessibilityLabel(text)
    }
}

struct SourceStatusPill: View {
    let name: String
    let marker: SourceMarker
    let state: SourceState

    var body: some View {
        HStack(spacing: 6) {
            if state == .searching {
                ProgressView()
                    .controlSize(.mini)
                    .accessibilityHidden(true)
            } else {
                SourceMarkerView(marker: marker)
            }
            Text(name)
                .bold()
            Text(Wording.sourceStatus(state))
                .fontWeight(.regular)
                .foregroundStyle(Color.quietText)
        }
        .modifier(PillChrome())
        .help(Wording.spokenStatus(name, state))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Wording.spokenStatus(name, state))
    }
}

struct SourceStatusRow: View {
    let search: BookSearch

    @Environment(AppModel.self) private var model

    var body: some View {
        WrapLayout(spacing: 8) {
            ForEach(search.sources, id: \.source) { status in
                SourceStatusPill(
                    name: model.words.name(status.source), marker: model.words.marker(status.source),
                    state: status.state)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Sources")
        .accessibilityIdentifier("addBook.statuses")
    }
}

struct WrapLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let placed = arrange(subviews, width: proposal.width ?? .infinity)
        return CGSize(width: placed.width, height: placed.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let placed = arrange(subviews, width: bounds.width)
        for (index, origin) in placed.origins.enumerated() {
            subviews[index].place(
                at: CGPoint(x: bounds.minX + origin.x, y: bounds.minY + origin.y), proposal: .unspecified)
        }
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> (origins: [CGPoint], width: CGFloat, height: CGFloat) {
        var origins: [CGPoint] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var widest: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            origins.append(CGPoint(x: x, y: y))
            widest = max(widest, x + size.width)
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return (origins, widest, y + rowHeight)
    }
}
