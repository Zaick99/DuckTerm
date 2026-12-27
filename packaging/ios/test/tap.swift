// Tocca lo schermo del simulatore: coppie x y, in frazioni della sua finestra.
import CoreGraphics
import Foundation

let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let wins = all.filter { $0["kCGWindowOwnerName"] as? String == "Simulator" && $0["kCGWindowLayer"] as? Int == 0 }
    .compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }
guard let r = wins.max(by: { $0.height < $1.height }) else { print("no Simulator window"); exit(1) }
print("window", r)
let n = CommandLine.arguments.dropFirst().compactMap(Double.init)
let bar = 28.0
for i in stride(from: 0, to: n.count, by: 2) {
    let p = CGPoint(x: r.minX + r.width * n[i], y: r.minY + bar + (r.height - bar) * n[i + 1])
    for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(120_000)
    }
    usleep(500_000)
}
