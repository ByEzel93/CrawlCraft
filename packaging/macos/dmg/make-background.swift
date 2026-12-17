// Draws the CrawlCraft disk image's window background: the engraved toad on its green field on
// the left, and on the right the two-tone name, a caption, a crawl-path arrow between the app and
// Applications, and the install hint. Text is set in the Roboto the app bundles.
//
// Run from the repository root:
//   swift packaging/macos/dmg/make-background.swift
// It writes packaging/macos/dmg/background.png (660x400), background@2x.png (1320x800) and
// background.tiff (both, for Retina screens). The icon positions in settings.py match it.

import AppKit
import CoreText

let root = FileManager.default.currentDirectoryPath
let out = "\(root)/packaging/macos/dmg"
for name in ["Roboto-Regular", "Roboto-Bold"] {
    let url = URL(fileURLWithPath: "\(root)/crates/ui-egui/assets/fonts/\(name).ttf") as CFURL
    CTFontManagerRegisterFontsForURL(url, .process, nil)
}

func rgb(_ hex: UInt32, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255, blue: CGFloat(hex & 0xff) / 255, alpha: a)
}

let green = rgb(0x59ad1e)
let ink = rgb(0x17191b)
let paper = rgb(0xf5f5f1)
let rule = rgb(0xd3d5cd)
let muted = rgb(0x6d716a)

let W: CGFloat = 660, H: CGFloat = 400, panel: CGFloat = 230

/// Text with letter spacing, its left baseline at (x, y) in top-down coordinates.
func text(_ s: String, font: String, size: CGFloat, color: NSColor, kern: CGFloat = 0, x: CGFloat, y: CGFloat) -> CGFloat {
    let f = NSFont(name: font, size: size) ?? NSFont.systemFont(ofSize: size)
    let a = NSAttributedString(string: s, attributes: [.font: f, .foregroundColor: color, .kern: kern])
    a.draw(at: NSPoint(x: x, y: H - y - f.ascender))
    return a.size().width
}

func draw(scale: CGFloat) -> NSBitmapImageRep {
    // Tagged sRGB, so Finder shows the app colour as it is in the icon.
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(W * scale), pixelsHigh: Int(H * scale), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .calibratedRGB, bytesPerRow: 0, bitsPerPixel: 0)!.retagging(with: .sRGB)!
    rep.size = NSSize(width: W, height: H)
    NSGraphicsContext.saveGraphicsState()
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ctx
    ctx.imageInterpolation = .high

    paper.setFill(); NSRect(x: 0, y: 0, width: W, height: H).fill()

    // Left: the toad, cut from the icon's master render, on the full green field.
    green.setFill(); NSRect(x: 0, y: 0, width: panel, height: H).fill()
    if let icon = NSImage(contentsOfFile: "\(root)/assets/app-icon/crawlcraft-1024.png") {
        // Source rect in the 1024 render (bottom-up): x 300...870, the full height inside the
        // rounded corners; its corners there are green field, so the cut is seamless.
        let src = NSRect(x: 300, y: 1024 - 1007, width: 570, height: 991)
        icon.draw(in: NSRect(x: 0, y: 0, width: panel, height: H), from: src, operation: .sourceOver, fraction: 1)
    }
    ink.setFill(); NSRect(x: panel, y: 0, width: 2, height: H).fill()

    // Right: the name, a rule with a green mark, the caption.
    let left: CGFloat = 268, right: CGFloat = 624
    let w = text("Crawl", font: "Roboto-Bold", size: 40, color: ink, kern: -0.6, x: left, y: 46)
    _ = text("Craft", font: "Roboto-Bold", size: 40, color: green, kern: -0.6, x: left + w, y: 46)
    rule.setFill(); NSRect(x: left, y: H - 106, width: right - left, height: 1).fill()
    green.setFill(); NSRect(x: left, y: H - 108.5, width: 22, height: 6).fill()
    _ = text("WEBSITE CRAWLER  ·  SEO AUDIT", font: "Roboto-Regular", size: 10.5, color: muted, kern: 1.6, x: left, y: 118)

    // The crawl path from the app to Applications: linked nodes ending in an arrowhead.
    let y = H - 214, x0: CGFloat = 404, x1: CGFloat = 494
    rule.setStroke()
    let line = NSBezierPath(); line.move(to: NSPoint(x: x0, y: y)); line.line(to: NSPoint(x: x1 - 8, y: y)); line.lineWidth = 1.5
    muted.setStroke(); line.stroke()
    for (i, nx) in [x0, x0 + 30, x0 + 60].enumerated() {
        let r: CGFloat = i == 0 ? 4.5 : 3.5
        let dot = NSBezierPath(ovalIn: NSRect(x: nx - r, y: y - r, width: r * 2, height: r * 2))
        (i == 0 ? green : paper).setFill(); dot.fill()
        if i > 0 { dot.lineWidth = 1.5; muted.setStroke(); dot.stroke() }
    }
    let head = NSBezierPath()
    head.move(to: NSPoint(x: x1, y: y)); head.line(to: NSPoint(x: x1 - 11, y: y + 6.5)); head.line(to: NSPoint(x: x1 - 11, y: y - 6.5)); head.close()
    green.setFill(); head.fill()

    // Footer.
    // Kept clear of the bottom 30 pt, where Finder may show its path bar.
    rule.setFill(); NSRect(x: left, y: H - 322, width: right - left, height: 1).fill()
    _ = text("DRAG CRAWLCRAFT ONTO APPLICATIONS TO INSTALL", font: "Roboto-Regular", size: 10.5, color: muted, kern: 1.6, x: left, y: 336)

    NSGraphicsContext.restoreGraphicsState()
    return rep
}

for (scale, name) in [(CGFloat(1), "background.png"), (CGFloat(2), "background@2x.png")] {
    let data = draw(scale: scale).representation(using: .png, properties: [:])!
    try! data.write(to: URL(fileURLWithPath: "\(out)/\(name)"))
}
let tiff = Process()
tiff.executableURL = URL(fileURLWithPath: "/usr/bin/tiffutil")
tiff.arguments = ["-cathidpicheck", "\(out)/background.png", "\(out)/background@2x.png", "-out", "\(out)/background.tiff"]
try! tiff.run(); tiff.waitUntilExit()
print("wrote \(out)/background.png, background@2x.png and background.tiff")
