// Tocca lo schermo del simulatore: coppie x y, in frazioni della sua finestra.
import CoreGraphics
import Foundation
import AppKit

// Read a simulator screenshot, not the desktop. On first use the QuickPath
// tutorial covers the keys. Never dismiss it unless the blue button is visible.
if CommandLine.arguments.count == 2 {
    let data = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
    let image = NSBitmapImageRep(data: data)!
    func pixel(_ x: Double, _ y: Double) -> NSColor {
        image.colorAt(x: Int(x * Double(image.pixelsWide)), y: Int(y * Double(image.pixelsHigh)))!.usingColorSpace(.deviceRGB)!
    }
    let blue = (350...650).filter { i in
        (946...966).contains { j in
            let c = pixel(Double(i)/1000, Double(j)/1000)
            return c.blueComponent > 0.7 && c.redComponent < 0.35
        }
    }
    if blue.count > 20 { print("tutorial"); exit(0) }
    // Nine evenly spaced keys in the home row, separated by darker gaps.
    for y in 745...780 {
        let row = Double(y)/1000
        let keys = (1...8).filter { k in
            pixel(Double(k)/10, row).greenComponent > pixel(Double(k)/10 + 0.05, row).greenComponent + 0.045
        }
        if keys.count >= 7 { print("ready"); exit(0) }
    }
    print("waiting"); exit(0)
}

let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let wins = all.filter { $0["kCGWindowOwnerName"] as? String == "Simulator" && $0["kCGWindowLayer"] as? Int == 0 }
    .compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }
guard let r = wins.max(by: { $0.height < $1.height }) else { print("no Simulator window"); exit(1) }
print("window", r)
let n = CommandLine.arguments.dropFirst().compactMap(Double.init)
// Full screen is bottom-aligned; the toolbar differs between Xcode versions.
let bar = r.height - r.width * 2622.0 / 1206.0
for i in stride(from: 0, to: n.count, by: 2) {
    let p = CGPoint(x: r.minX + r.width * n[i], y: r.minY + bar + (r.height - bar) * n[i + 1])
    for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(120_000)
    }
    usleep(500_000)
}
