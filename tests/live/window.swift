import AppKit
import Foundation

// Keep the fixture on screen, behind the user's windows, without taking focus.
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let frame = NSRect(x: 64, y: 64, width: 320, height: 180)

// Counts display refreshes in binary: ten 20-point squares along the bottom,
// the lowest bit on the left, white for one.
final class Counter: NSView {
    var count = 0
    var bits: [CALayer] = []
    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        for n in 0..<10 {
            let bit = CALayer()
            bit.frame = CGRect(x: 20 + n * 28, y: 20, width: 20, height: 20)
            layer!.addSublayer(bit)
            bits.append(bit)
        }
    }
    required init?(coder: NSCoder) { fatalError() }
    @objc func tick() {
        count += 1
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (n, bit) in bits.enumerated() {
            bit.backgroundColor = (count >> n) & 1 == 1 ? .white : .black
        }
        CATransaction.commit()
    }
}
func window(_ frame: NSRect, _ title: String, _ color: NSColor) -> NSWindow {
    let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.title = title
    window.backgroundColor = color
    return window
}
let fixture = window(frame, "agent-snip live fixture", NSColor(srgbRed: 0.1, green: 0.4, blue: 0.6, alpha: 1))
let counter = Counter(frame: NSRect(origin: .zero, size: frame.size))
fixture.contentView = counter
fixture.orderBack(nil)
let link = counter.displayLink(target: counter, selector: #selector(Counter.tick))
link.add(to: .main, forMode: .common)
// Covers the lower half, counter included.
let cover = window(NSRect(x: 40, y: 40, width: 380, height: 90), "agent-snip live cover", .red)
cover.order(.above, relativeTo: fixture.windowNumber)
try String(fixture.windowNumber).write(toFile: CommandLine.arguments[1], atomically: true, encoding: .utf8)
app.run()
