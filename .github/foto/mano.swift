// Tocca e scrive in una finestra: `mano <programma> x,y t:testo r w:secondi …`, x e y in frazioni della finestra.
import CoreGraphics
import Foundation

let a = Array(CommandLine.arguments.dropFirst())
func window() -> (CGRect, Int) {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    let w = all.filter { $0["kCGWindowOwnerName"] as? String == a[0] && $0["kCGWindowLayer"] as? Int == 0 }
        .map { (CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary)!, $0["kCGWindowNumber"] as! Int) }
    guard let r = w.max(by: { $0.0.height < $1.0.height }) else { print("no window"); exit(1) }
    return r
}
let codes: [Character: CGKeyCode] = ["a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "c": 8, "r": 15, "t": 17, "o": 31, "u": 32, "i": 34, "l": 37, "k": 40, "n": 45, "w": 13, "e": 14, " ": 49, "p": 35, "j": 38]
func key(_ k: CGKeyCode) {
    for down in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: k, keyDown: down)?.post(tap: .cghidEventTap); usleep(40_000) }
}
if a.count == 1 { print(window().1); exit(0) }
let bar = a[0] == "Simulator" ? 28.0 : 0.0
for s in a.dropFirst() {
    if s == "r" { key(36) }
    else if s.hasPrefix("w:") { sleep(UInt32(s.dropFirst(2))!) }
    else if s.hasPrefix("t:") { for c in s.dropFirst(2) { key(codes[c]!) } }
    else {
        let n = s.split(separator: ",").compactMap { Double($0) }, r = window().0
        let p = CGPoint(x: r.minX + r.width * n[0], y: r.minY + bar + (r.height - bar) * n[1])
        for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
            usleep(120_000)
        }
        usleep(400_000)
    }
}
