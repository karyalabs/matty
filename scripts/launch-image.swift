// Draws the iPhone's launch screen picture, which is what `Splash` in
// apps/mobile/lib/welcome.dart shows once the app runs. Run it after changing
// either: swift scripts/launch-image.swift
import AppKit

let folder = "apps/mobile/ios/Runner/Assets.xcassets/LaunchImage.imageset"
let size = NSSize(width: 120, height: 114)

func color(_ hex: Int) -> NSColor {
    NSColor(
        srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255,
        blue: CGFloat(hex & 255) / 255, alpha: 1)
}

func arch(_ left: CGFloat) -> CGPath {
    let path = CGMutablePath()
    path.move(to: CGPoint(x: left, y: 44))
    path.addLine(to: CGPoint(x: left, y: 22))
    path.addArc(
        center: CGPoint(x: left + 22, y: 22), radius: 22, startAngle: .pi, endAngle: 0,
        clockwise: false)
    path.addLine(to: CGPoint(x: left + 44, y: 44))
    path.closeSubpath()
    return path
}

func draw(_ name: String, scale: Int, first: Int, second: Int, both: Int, text: Int) throws {
    let image = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(size.width) * scale,
        pixelsHigh: Int(size.height) * scale, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        .retagging(with: .sRGB)!
    let context = NSGraphicsContext(bitmapImageRep: image)!.cgContext
    context.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    // From the top left, as the app draws.
    context.translateBy(x: 0, y: size.height)
    context.scaleBy(x: 1, y: -1)

    context.saveGState()
    context.translateBy(x: (size.width - 96) / 2, y: 0)
    context.scaleBy(x: 96 / 68, y: 96 / 68)
    for (path, hex) in [
        (arch(0), first), (arch(24), second), (arch(0).intersection(arch(24)), both),
    ] {
        context.addPath(path)
        context.setFillColor(color(hex).cgColor)
        context.fillPath()
    }
    context.restoreGState()

    let font = NSFont.systemFont(ofSize: 28, weight: .bold)
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(
            string: "Matty",
            attributes: [.font: font, .foregroundColor: color(text), .kern: -0.6]))
    let width = CTLineGetTypographicBounds(line, nil, nil, nil)
    // A line of 28 times 1.2, 18 below the mark.
    let baseline = 96 * 44 / 68.0 + 18 + 33.6 * font.ascender / (font.ascender - font.descender)
    context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
    context.textPosition = CGPoint(x: (size.width - width) / 2, y: baseline)
    CTLineDraw(line, context)

    let suffix = scale == 1 ? "" : "@\(scale)x"
    try image.representation(using: .png, properties: [:])!
        .write(to: URL(fileURLWithPath: "\(folder)/\(name)\(suffix).png"))
}

for scale in 1...3 {
    try draw(
        "LaunchImage", scale: scale, first: 0x3d5afe, second: 0xff4f7b, both: 0x3d1c7a,
        text: 0x17181a)
    try draw(
        "LaunchImageDark", scale: scale, first: 0x5c76ff, second: 0xff5c86, both: 0xff96ff,
        text: 0xececef)
}
