// `stream-text`: a heading and a line under it that write themselves out when they change, the
// way generated text arrives.
//
// The change is one gesture in two overlapping parts. The words that were there go first, as one
// block: out of focus, up a little, and away, over a quarter of a second. The new ones begin
// before the old have quite gone: the heading glyph by glyph, each coming into focus as it
// rises into place, and the line under it word by word, a little behind the heading and calmer
// (it is small type: its words only clear, they do not move). Nothing snaps: a glyph is drawn
// the same way whether it is arriving or has arrived, and the old words are never cut off.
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
    private var pending = false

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
        // (the two texts may arrive one after the other: they are shown once, together)
        guard !pending else { return }
        pending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.pending = false
            self.model.show()
        }
    }
}

/// One showing of a heading and its line.
private struct StreamPage: Identifiable, Equatable {
    let id: Int
    let heading: String
    let line: String
    /// It has been replaced, and is on its way out.
    var leaving = false
}

private final class StreamModel: ObservableObject {
    var heading = ""
    var line = ""
    @Published var pages: [StreamPage] = []
    private var serial = 0

    /// Shows the texts as a new page; the one before it leaves.
    func show() {
        serial += 1
        let id = serial
        for i in pages.indices { pages[i].leaving = true }
        pages.append(StreamPage(id: id, heading: heading, line: line))
        // a page that has left is taken away once it can no longer be seen
        DispatchQueue.main.asyncAfter(deadline: .now() + streamLeave + 0.1) { [weak self] in
            self?.pages.removeAll { $0.leaving && $0.id < id }
        }
    }
}

/// Seconds the old words take to leave, and how long after they start the new ones begin.
private let streamLeave = 0.26
private let streamLead = 0.12
/// The heading: seconds between its glyphs, and the seconds one takes to arrive.
private let headingGap = 0.022
private let headingTake = 0.5
/// The line: how long after the heading it begins, seconds between its words, and the seconds one takes.
private let lineAfter = 0.14
private let lineGap = 0.042
private let lineTake = 0.55

/// Which word of the line a run of text is.
private struct WordAttribute: TextAttribute {
    let index: Int
}

/// Draws a text as far as `elapsed` seconds have brought it. Each unit (a glyph of the heading,
/// a word of the line) starts `gap` after the one before and takes `take` to come into focus.
private struct StreamRenderer: TextRenderer {
    var elapsed: Double
    let after: Double
    let gap: Double
    let take: Double
    /// The blur a unit starts from, and how far below its place, in points.
    let blur: Double
    let rise: Double
    /// Units are the line's words (runs carrying a `WordAttribute`) rather than glyphs.
    let byWord: Bool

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
                if byWord {
                    draw(run, unit: run[WordAttribute.self]?.index ?? n, in: &context)
                    n += 1
                } else {
                    for glyph in run {
                        draw(glyph, unit: n, in: &context)
                        n += 1
                    }
                }
            }
        }
    }

    private func arrived(_ unit: Int) -> Double {
        let t = (elapsed - after - Double(unit) * gap) / take
        if t <= 0 { return 0 }
        if t >= 1 { return 1 }
        // quick to appear, long to settle
        return 1 - pow(1 - t, 3)
    }

    private func draw(_ run: Text.Layout.Run, unit: Int, in context: inout GraphicsContext) {
        let a = arrived(unit)
        if a <= 0 { return }
        var copy = context
        prepare(&copy, a)
        copy.draw(run, options: .disablesSubpixelQuantization)
    }

    private func draw(_ glyph: Text.Layout.RunSlice, unit: Int, in context: inout GraphicsContext) {
        let a = arrived(unit)
        if a <= 0 { return }
        var copy = context
        prepare(&copy, a)
        copy.draw(glyph, options: .disablesSubpixelQuantization)
    }

    private func prepare(_ context: inout GraphicsContext, _ a: Double) {
        guard a < 1 else { return }
        context.opacity = min(1, a * 1.2)
        // (the blur is the costly part: under a third of a point nothing of it shows)
        let radius = blur * (1 - a)
        if radius > 0.3 { context.addFilter(.blur(radius: radius)) }
        if rise != 0 { context.translateBy(x: 0, y: rise * (1 - a)) }
    }
}

/// The demo's face (Allo, bundled with the app), or the system's at that weight if it is missing.
private func allo(_ name: String, _ size: CGFloat, _ weight: Font.Weight) -> Font {
    UIFont(name: name, size: size) != nil ? .custom(name, fixedSize: size) : .system(size: size, weight: weight)
}

/// One page: it writes itself out from the moment it appears, and goes when it is `leaving`.
private struct StreamPageView: View {
    let page: StreamPage
    @State private var elapsed = 0.0

    /// The line, a run a word, so the renderer can bring it in word by word.
    private var words: Text {
        var text = Text("")
        for (i, word) in page.line.split(separator: " ").enumerated() {
            text = text + Text(i == 0 ? String(word) : " " + word).customAttribute(WordAttribute(index: i))
        }
        return text
    }

    var body: some View {
        let ink = Color(.sRGB, red: 30 / 255, green: 28 / 255, blue: 24 / 255, opacity: 1)
        let lineStart = streamLead + lineAfter
        let wordCount = Double(page.line.split(separator: " ").count)
        let total = max(streamLead + Double(page.heading.count) * headingGap + headingTake, lineStart + wordCount * lineGap + lineTake) + 0.05
        // (the name and what to do are one thing: closer to each other than the name is to the count above)
        VStack(alignment: .leading, spacing: 2) {
            Text(page.heading)
                .font(allo("Allo-Bold", 26, .bold))
                .tracking(-0.3)
                .foregroundStyle(ink.opacity(0.88))
                .textRenderer(StreamRenderer(elapsed: elapsed, after: streamLead, gap: headingGap, take: headingTake, blur: 6, rise: 4, byWord: false))
            words
                .font(allo("Allo-Regular", 15, .regular))
                .lineSpacing(3)
                .foregroundStyle(ink.opacity(0.62))
                .textRenderer(StreamRenderer(elapsed: elapsed, after: lineStart, gap: lineGap, take: lineTake, blur: 4, rise: 0, byWord: true))
        }
        // (the renderer's room for the blur widens what the text is given by as much on each
        // side: taken back here, so a line wraps inside the box)
        .padding(.trailing, 24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        // leaving: out of focus, up a little, and away, as one block
        .blur(radius: page.leaving ? 6 : 0)
        .opacity(page.leaving ? 0 : 1)
        .offset(y: page.leaving ? -5 : 0)
        .animation(.easeIn(duration: streamLeave), value: page.leaving)
        .onAppear {
            withAnimation(.linear(duration: total)) { elapsed = total }
        }
    }
}

private struct StreamBody: View {
    @ObservedObject var model: StreamModel

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(model.pages) { page in
                StreamPageView(page: page)
            }
        }
    }
}
#endif
