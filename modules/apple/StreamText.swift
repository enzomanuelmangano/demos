// `stream-text`: a heading and a line under it that write themselves out when they change, the
// way generated text arrives: each glyph comes into focus in turn (a real Gaussian blur that
// narrows to nothing, as it fades up and settles a few points into place), the heading first
// and the line after it without a break. The text they replace blurs away.
//
// The glyphs are drawn by a SwiftUI `TextRenderer`, so the text is laid out, wrapped and read
// out by the system as any `Text` is; only its drawing is ours.
//
// Props:
//   heading, line   the two texts
#if os(iOS)
import SwiftUI
import UIKit

final class StreamText: ExactNativeInstance {
    private let model = StreamModel()
    private let host: UIHostingController<StreamBody>

    init(props: [String: String], events: ExactNativeEvents) {
        host = UIHostingController(rootView: StreamBody(model: model))
        host.safeAreaRegions = []
        host.view.backgroundColor = .clear
        // Words to read, never a touch target: what lies under them takes the drags.
        host.view.isUserInteractionEnabled = false
        super.init(events: events)
        try? setProps(props)
    }

    override var view: ExactNativeView { host.view }

    override func setProps(_ props: [String: String]) throws {
        let (heading, line) = (props["heading"] ?? "", props["line"] ?? "")
        guard heading != model.heading || line != model.line else { return }
        model.heading = heading
        model.line = line
        model.serial += 1
    }
}

private final class StreamModel: ObservableObject {
    var heading = ""
    var line = ""
    /// Counts the texts shown: each one is a new page of words.
    @Published var serial = 0
}

/// Seconds between one glyph starting and the next, and the seconds a glyph takes to arrive.
private let streamGap = 0.018
private let streamTake = 0.5

/// Draws a text's glyphs as far as `elapsed` seconds have brought them: glyph n starts at
/// `after + n * streamGap` and takes `streamTake` to come into focus.
private struct StreamRenderer: TextRenderer {
    var elapsed: Double
    var after: Double

    var animatableData: Double {
        get { elapsed }
        set { elapsed = newValue }
    }

    /// Room for the blur around the text.
    var displayPadding: EdgeInsets { EdgeInsets(top: 12, leading: 12, bottom: 12, trailing: 12) }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        var n = 0
        for line in layout {
            for run in line {
                for glyph in run {
                    let t = (elapsed - after - Double(n) * streamGap) / streamTake
                    n += 1
                    if t <= 0 { continue }
                    if t >= 1 {
                        context.draw(glyph)
                        continue
                    }
                    // quick to appear, long to settle
                    let arrived = 1 - pow(1 - t, 3)
                    var copy = context
                    copy.opacity = min(1, arrived * 1.15)
                    // (the blur is the costly part, and under a point of it nothing shows: only
                    // the few glyphs at the front of the wave are filtered)
                    let blur = 7 * (1 - arrived)
                    if blur > 1 { copy.addFilter(.blur(radius: blur)) }
                    copy.translateBy(x: 0, y: 5 * (1 - arrived))
                    copy.draw(glyph, options: .disablesSubpixelQuantization)
                }
            }
        }
    }
}

/// The demo's face (Allo, bundled with the app), or the system's at that weight if it is missing.
private func allo(_ name: String, _ size: CGFloat, _ weight: Font.Weight) -> Font {
    UIFont(name: name, size: size) != nil ? .custom(name, fixedSize: size) : .system(size: size, weight: weight)
}

/// One text and its line, writing themselves out from the moment they appear.
private struct StreamPage: View {
    let heading: String
    let line: String
    @State private var elapsed = 0.0

    var body: some View {
        // the line starts as the heading's last glyphs are still arriving
        let headingTime = Double(heading.count) * streamGap + 0.1
        let total = headingTime + Double(line.count) * streamGap + streamTake + 0.1
        VStack(alignment: .leading, spacing: 6) {
            Text(heading)
                .font(allo("Allo-Bold", 26, .bold))
                .tracking(-0.3)
                .foregroundStyle(Color(.sRGB, red: 30 / 255, green: 28 / 255, blue: 24 / 255, opacity: 0.88))
                .textRenderer(StreamRenderer(elapsed: elapsed, after: 0))
            Text(line)
                .font(allo("Allo-Regular", 15, .regular))
                .lineSpacing(3)
                .foregroundStyle(Color(.sRGB, red: 30 / 255, green: 28 / 255, blue: 24 / 255, opacity: 0.62))
                .textRenderer(StreamRenderer(elapsed: elapsed, after: headingTime))
        }
        // (the renderer's room for the blur widens what the text is given by as much on each
        // side: taken back here, so a line wraps inside the box)
        .padding(.trailing, 24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .onAppear {
            withAnimation(.linear(duration: total)) { elapsed = total }
        }
    }
}

/// How the words that are replaced leave: out of focus, and away.
private struct StreamLeave: ViewModifier {
    let gone: Bool
    func body(content: Content) -> some View {
        content.blur(radius: gone ? 8 : 0).opacity(gone ? 0 : 1)
    }
}

private struct StreamBody: View {
    @ObservedObject var model: StreamModel

    var body: some View {
        ZStack(alignment: .topLeading) {
            StreamPage(heading: model.heading, line: model.line)
                .id(model.serial)
                .transition(.asymmetric(insertion: .identity,
                                        removal: .modifier(active: StreamLeave(gone: true), identity: StreamLeave(gone: false))))
        }
        .animation(.easeOut(duration: 0.22), value: model.serial)
    }
}
#endif
