import AppKit
import Foundation

// Keep the fixture on screen, behind the user's windows, without taking focus.
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let frame = NSRect(x: 64, y: 64, width: 320, height: 180)
let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
window.title = "agent-snip live fixture"
window.backgroundColor = NSColor(srgbRed: 0.1, green: 0.4, blue: 0.6, alpha: 1)
window.orderBack(nil)
try String(window.windowNumber).write(toFile: CommandLine.arguments[1], atomically: true, encoding: .utf8)
app.run()
