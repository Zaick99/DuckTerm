// Tocca e scrive in una finestra: `mano <programma> x,y t:testo r w:secondi …`, x e y in frazioni della finestra.
import CoreGraphics
import Foundation
import ImageIO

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
func tap(_ k: CGKeyCode, _ f: CGEventFlags) {
    for down in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: k, keyDown: down); e?.flags = f; e?.post(tap: .cghidEventTap); usleep(60_000) }
}
// `mano px foto x y`: esce 0 se lì c'è l'arancio.
if a[0] == "px" {
    let im = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(URL(fileURLWithPath: a[1]) as CFURL, nil)!, 0, nil)!
    var b = [UInt8](repeating: 0, count: 4)
    let c = CGContext(data: &b, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    let x = CGFloat(im.width) * Double(a[2])!, y = CGFloat(im.height) * (1 - Double(a[3])!)
    c.draw(im, in: CGRect(x: -x, y: -y, width: CGFloat(im.width), height: CGFloat(im.height)))
    print(b); exit(b[0] > 200 && b[2] < 90 ? 0 : 1)
}
if a.count == 1 { print(window().1); exit(0) }
for s in a.dropFirst() {
    if s == "r" { key(36) }
    else if s == "hw" { tap(40, [.maskCommand, .maskShift]) }
    else if s == "del" { key(51) }
    else if s.hasPrefix("w:") { sleep(UInt32(s.dropFirst(2))!) }
    else if s.hasPrefix("t:") { for c in s.dropFirst(2) { key(codes[c]!) } }
    else {
        let n = s.split(separator: ",").compactMap { Double($0) }, r = window().0
        // Sopra lo schermo del telefono sta la barra della finestra.
        let bar = a[0] == "Simulator" ? max(0, r.height - r.width * 2622 / 1206) : 0
        print(r, bar, n)
        let p = CGPoint(x: r.minX + r.width * n[0], y: r.minY + bar + (r.height - bar) * n[1])
        for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
            usleep(120_000)
        }
        usleep(400_000)
    }
}
