import AppKit
import SwiftUI

extension NSColor {
  convenience init(hex: Int) {
    self.init(
      srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
      blue: CGFloat(hex & 255) / 255, alpha: 1)
  }
}
func fill(_ rect: CGRect, _ color: NSColor, _ r: CGFloat = 0) {
  color.setFill()
  NSBezierPath(roundedRect: rect, xRadius: r, yRadius: r).fill()
}
func label(
  _ s: String, _ rect: CGRect, _ size: CGFloat, _ color: NSColor, _ weight: NSFont.Weight = .medium,
  center: Bool = false
) {
  let p = NSMutableParagraphStyle()
  p.alignment = center ? .center : .left
  p.lineBreakMode = .byTruncatingTail
  let f = NSFont.systemFont(ofSize: size, weight: weight)
  let attrs: [NSAttributedString.Key: Any] = [
    .font: f, .foregroundColor: color, .paragraphStyle: p,
  ]
  let h = (s as NSString).size(withAttributes: attrs).height
  (s as NSString).draw(
    in: CGRect(x: rect.minX, y: rect.midY - h / 2, width: rect.width, height: h + 1),
    withAttributes: attrs)
}
@MainActor final class Ink: NSView {
  override var isFlipped: Bool { true }
  var verb = Verb.circle
  var text = "", caption = ""
  var fg = NSColor.white, bg = NSColor(hex: 0x1d263c)
  var accent = NSColor(hex: 0x1976ff)
  var layout: GuideLayout?
  var order: Int?
  var badgeID: UInt64 = 0
  var card: CGRect { layout?.card ?? .zero }
  private func local(_ p: CGPoint) -> CGPoint {
    CGPoint(x: p.x - (layout?.union.minX ?? 0), y: p.y - (layout?.union.minY ?? 0))
  }
  private func local(_ r: CGRect) -> CGRect { CGRect(origin: local(r.origin), size: r.size) }
  private func stroke(_ p: NSBezierPath, width: CGFloat) {
    p.lineCapStyle = .round
    p.lineJoinStyle = .round
    NSColor.white.withAlphaComponent(0.93).setStroke()
    p.lineWidth = width + 3
    p.stroke()
    accent.setStroke()
    p.lineWidth = width
    p.stroke()
  }
  static func paragraph() -> NSMutableParagraphStyle {
    let p = NSMutableParagraphStyle()
    p.lineSpacing = 2
    p.lineBreakMode = .byWordWrapping
    return p
  }
  static func captionFont(_ text: String) -> NSFont {
    text.isEmpty ? .systemFont(ofSize: 15, weight: .medium) : .systemFont(ofSize: 13)
  }
  override func draw(_ dirtyRect: NSRect) {
    if verb == .move {
      let r = CGRect(x: 0, y: 0, width: 37, height: 37)
      NSGradient(colors: [accent.withAlphaComponent(0.66), accent.withAlphaComponent(0.02)])?.draw(
        in: NSBezierPath(ovalIn: r), relativeCenterPosition: .zero)
      let p = NSBezierPath()
      p.move(to: CGPoint(x: 9, y: 7))
      for q in [CGPoint(x: 29, y: 19), CGPoint(x: 20, y: 21), CGPoint(x: 16, y: 30)] {
        p.line(to: q)
      }
      p.close()
      NSColor.white.setStroke()
      p.lineWidth = 3.2
      p.lineJoinStyle = .round
      p.stroke()
      accent.setFill()
      p.fill()
      return
    }
    guard let layout else { return }
    let t = local(layout.target)
    let b = local(layout.card)
    if verb != .note {
      let p =
        verb == .circle
        ? NSBezierPath(ovalIn: t.insetBy(dx: -t.width * 0.13, dy: -t.height * 0.15))
        : NSBezierPath(roundedRect: t, xRadius: 9, yRadius: 9)
      if verb != .arrow { stroke(p, width: 2.7) }
      let start = local(layout.start)
      let tip = local(layout.tip)
      let knee = local(layout.control)
      let a = NSBezierPath()
      a.move(to: start)
      a.curve(to: tip, controlPoint1: knee, controlPoint2: knee)
      let angle = atan2(tip.y - knee.y, tip.x - knee.x)
      for k in [-0.55, 0.55] {
        a.move(to: tip)
        a.line(to: CGPoint(x: tip.x - 10 * cos(angle + k), y: tip.y - 10 * sin(angle + k)))
      }
      stroke(a, width: 2.8)
    }
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = NSColor.black.withAlphaComponent(0.24)
    shadow.shadowBlurRadius = 9
    shadow.shadowOffset = CGSize(width: 0, height: -2)
    shadow.set()
    fill(b, bg.withAlphaComponent(0.97), 13)
    NSGraphicsContext.restoreGraphicsState()
    let rim = NSBezierPath(roundedRect: b, xRadius: 13, yRadius: 13)
    NSColor.white.withAlphaComponent(0.34).setStroke()
    rim.lineWidth = 0.8
    rim.stroke()
    var left = b.minX + 14
    if let order {
      let dot = CGRect(x: b.minX + 9, y: b.minY + 8, width: 20, height: 20)
      fill(dot, accent, 10)
      label(String(order), dot, 12, .white, .bold, center: true)
      left += 25
    }
    if !text.isEmpty {
      label(
        text, CGRect(x: left, y: b.minY + 6, width: b.maxX - left - 12, height: 24), 14, fg,
        .semibold)
    }
    if !caption.isEmpty {
      let y = b.minY + (text.isEmpty ? 10 : 31)
      let zone = CGRect(x: left, y: y, width: b.maxX - left - 12, height: b.maxY - y - 6)
      (caption as NSString).draw(
        with: zone,
        options: [.usesLineFragmentOrigin, .usesFontLeading, .truncatesLastVisibleLine],
        attributes: [
          .font: Self.captionFont(text), .foregroundColor: fg.withAlphaComponent(0.94),
          .paragraphStyle: Self.paragraph(),
        ])
    }
  }
}

@MainActor final class PointerHalo: NSView {
  var pressed = false { didSet { needsDisplay = true } }
  override func draw(_ dirtyRect: NSRect) {
    let circle = NSBezierPath(ovalIn: bounds.insetBy(dx: pressed ? 11 : 6, dy: pressed ? 11 : 6))
    let blue = NSColor(hex: 0x1a90ff)
    blue.withAlphaComponent(pressed ? 0.25 : 0.08).setFill()
    circle.fill()
    NSColor.white.withAlphaComponent(0.91).setStroke()
    circle.lineWidth = 4
    circle.stroke()
    blue.setStroke()
    circle.lineWidth = 2.3
    circle.stroke()
  }
}

@MainActor final class Marks: NSObject {
  var windows = [NSPanel]()
  var cursor: NSPanel?, closeButton: NSPanel?, hovered: NSPanel?
  var foreground = NSColor.white, background = NSColor(hex: 0x1d263c),
    accent = NSColor(hex: 0x1976ff)
  weak var panel: NSPanel?
  var remove: ((UInt64) -> Void)?
  private var displayOverlays = true
  func clear() {
    closeButton?.orderOut(nil)
    hovered = nil
    windows.forEach { $0.orderOut(nil) }
    windows = []
    hidePointer()
  }
  func hidePointer() {
    cursor?.orderOut(nil)
    cursor = nil
  }
  private func make(
    _ verb: Verb, _ r: CGRect, _ text: String = "", caption: String = "",
    layout: GuideLayout? = nil, order: Int? = nil
  ) -> NSPanel {
    let p = NSPanel(
      contentRect: r.flipped, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered,
      defer: false)
    p.isOpaque = false
    p.backgroundColor = .clear
    p.hasShadow = false
    p.hidesOnDeactivate = false
    p.ignoresMouseEvents = true
    p.level = .statusBar
    p.collectionBehavior = [.fullScreenAuxiliary, .ignoresCycle]
    let view = Ink(frame: CGRect(origin: .zero, size: r.size))
    view.verb = verb
    view.text = text
    view.caption = caption
    view.layout = layout
    view.order = order
    view.fg = foreground
    view.bg = background
    view.accent = accent
    p.contentView = view
    if displayOverlays {
      if verb != .move && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
        p.alphaValue = 0
        p.orderFrontRegardless()
        NSAnimationContext.runAnimationGroup {
          $0.duration = 0.12
          p.animator().alphaValue = 1
        }
      } else {
        p.orderFrontRegardless()
      }
    }
    return p
  }
  func pointer(_ point: CGPoint) {
    let r = CGRect(x: point.x - 9, y: point.y - 7, width: 37, height: 37)
    if let cursor { cursor.setFrameOrigin(r.flipped.origin) } else { cursor = make(.move, r) }
  }
  func halo(at point: CGPoint, pressed: Bool) {
    let rect = CGRect(x: point.x - 23, y: point.y - 23, width: 46, height: 46)
    if !(cursor?.contentView is PointerHalo) {
      hidePointer()
      let window = make(.move, rect)
      window.contentView = PointerHalo(frame: CGRect(origin: .zero, size: rect.size))
      cursor = window
    }
    cursor?.setFrameOrigin(rect.flipped.origin)
    (cursor?.contentView as? PointerHalo)?.pressed = pressed
  }
  func present(_ cards: [Badge], visible: Bool, preview: Bool) {
    let old = windows
    windows = []
    closeButton?.orderOut(nil)
    hovered = nil
    displayOverlays = visible && !preview
    for item in cards {
      let window = make(
        item.shape, item.layout.union, item.title, caption: item.caption, layout: item.layout,
        order: item.number)
      (window.contentView as? Ink)?.badgeID = item.id
      windows.append(window)
    }
    old.forEach { $0.orderOut(nil) }
    if !visible { hidePointer() }
  }
  func indicate(_ value: Indicator?) {
    guard let value else {
      hidePointer()
      return
    }
    if value.system {
      halo(at: value.point.point, pressed: value.pressed)
    } else {
      if cursor?.contentView is PointerHalo { hidePointer() }
      pointer(value.point.point)
    }
  }
  @objc func removeHovered() {
    if let id = (hovered?.contentView as? Ink)?.badgeID { remove?(id) }
  }
  func checkHover() {
    guard !windows.isEmpty else { return }
    let mouse = NSEvent.mouseLocation
    if closeButton?.isVisible == true && closeButton?.frame.contains(mouse) == true { return }
    guard
      let w = windows.last(where: {
        guard $0.isVisible, let v = $0.contentView as? Ink, let l = v.layout else { return false }
        return l.card.flipped.insetBy(dx: -10, dy: -10).contains(mouse)
          || l.target.flipped.insetBy(dx: -4, dy: -4).contains(mouse)
      }), let ink = w.contentView as? Ink
    else {
      closeButton?.orderOut(nil)
      hovered = nil
      return
    }
    if hovered === w { return }
    hovered = w
    if closeButton == nil {
      let p = NSPanel(
        contentRect: CGRect(x: 0, y: 0, width: 22, height: 22),
        styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
      p.backgroundColor = .clear
      p.isOpaque = false
      p.level = .popUpMenu
      p.hidesOnDeactivate = false
      p.collectionBehavior = [.fullScreenAuxiliary]
      let button = NSButton(
        image: NSImage(systemSymbolName: "xmark.circle.fill", accessibilityDescription: "删除标注")!,
        target: self, action: #selector(removeHovered))
      button.isBordered = false
      button.imageScaling = .scaleProportionallyUpOrDown
      button.contentTintColor = .labelColor
      p.contentView = button
      closeButton = p
    }
    let card = ink.card.flipped
    closeButton?.setFrameOrigin(CGPoint(x: card.minX - 8, y: card.maxY - 15))
    closeButton?.orderFrontRegardless()
  }
}
