#if GR_PREVIEW
  import SwiftUI
  import AppKit

  // Development-only visual tests. No desktop capture and no network calls.
  @MainActor enum Preview {
    enum Failure: Error { case missingView, bitmap, encoding }
    static func draw(_ panels: [NSWindow], _ path: URL, fixed: CGRect? = nil) throws {
      let views = panels.compactMap { p -> (CGRect, NSBitmapImageRep)? in
        guard let v = p.contentView else { return nil }
        v.layoutSubtreeIfNeeded()
        v.displayIfNeeded()
        guard let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return nil }
        v.cacheDisplay(in: v.bounds, to: rep)
        return (p.convertToScreen(v.bounds), rep)
      }
      guard views.count == panels.count else { throw Failure.missingView }
      let bounds =
        fixed ?? views.reduce(CGRect.null) { $0.union($1.0) }.insetBy(dx: -21, dy: -21).integral
      guard
        let b = NSBitmapImageRep(
          bitmapDataPlanes: nil, pixelsWide: Int(bounds.width) * 2,
          pixelsHigh: Int(bounds.height) * 2, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
          isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
        let ctx = NSGraphicsContext(bitmapImageRep: b)
      else { throw Failure.bitmap }
      NSGraphicsContext.saveGraphicsState()
      NSGraphicsContext.current = ctx
      ctx.cgContext.scaleBy(x: 2, y: 2)
      ctx.cgContext.translateBy(x: -bounds.minX, y: -bounds.minY)
      NSGradient(colors: [NSColor(hex: 0xdeeafa), NSColor(hex: 0xa9cef0), NSColor(hex: 0xa0b1ed)])?
        .draw(in: bounds, angle: 21)
      for (r, rep) in views {
        rep.draw(
          in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil
        )
      }
      ctx.flushGraphics()
      NSGraphicsContext.restoreGraphicsState()
      guard let png = b.representation(using: .png, properties: [:]) else { throw Failure.encoding }
      try png.write(to: path)
    }
    // Exercise the real hosting view's hit test and the same event handlers
    // as the mouse, without bringing a test window or another app to the front.
    static func clickLogo(_ s: Session, _ bar: Bar) throws {
      guard let root = bar.contentView else { throw Failure.missingView }
      root.layoutSubtreeIfNeeded()
      let point = CGPoint(x: root.frame.midX + s.appearance.offset, y: bar.frame.height - 32)
      let screenPoint = root.convert(point, from: nil)
      guard let view = root.hitTest(screenPoint) as? DragHandle.Handle else {
        print("Logo missed", s.appearance.phase, String(describing: root.hitTest(screenPoint)))
        throw Failure.missingView
      }
      for kind in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        guard
          let event = NSEvent.mouseEvent(
            with: kind, location: point, modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: bar.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1)
        else { throw Failure.missingView }
        if kind == .leftMouseDown { view.mouseDown(with: event) } else { view.mouseUp(with: event) }
      }
    }
    static func render(_ s: Session) async {
      do {
        guard let bar = s.panel else { throw Failure.missingView }
        let dir = URL(fileURLWithPath: CommandLine.arguments.last ?? "preview", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let path = { (name: String) in dir.appendingPathComponent(name + ".png") }
        s.send("preview", ["scene": "idle"])
        bar.adjust(s)
        try await Task.sleep(for: .milliseconds(170))
        try draw([bar], path("idle"))
        let bounds = CGRect(
          x: bar.frame.midX - 320, y: bar.frame.maxY - 214, width: 640, height: 360)
        for i in 0..<178 {
          let folded = (21..<68).contains(i) || (106..<112).contains(i) || (121..<128).contains(i)
          s.send("previewMove", ["ms": Int((Double(i) * 1000 / 60).rounded()), "folded": folded])
          bar.adjust(s)
          try await Task.sleep(for: .milliseconds(6))
          try draw([bar], path(String(format: "morph-%03d", i)), fixed: bounds)
          if i == 60 { try draw([bar], path("folded")) }
        }
        s.editing = false
        s.send("preview", ["scene": "working"])
        for _ in 0..<40 {
          s.refresh()
          try await Task.sleep(for: .milliseconds(15))
        }
        bar.adjust(s)
        try draw([bar], path("working"))
        s.stop()
        s.practice = true
        bar.adjust(s)
        for _ in 0..<40 {
          s.refresh()
          try await Task.sleep(for: .milliseconds(15))
        }
        s.send("preview", ["scene": "guide"])
        try await Task.sleep(for: .milliseconds(200))
        guard s.marks.windows.count == 2 else { throw Failure.missingView }
        try draw([bar] + s.marks.windows, path("guide"))
        s.stop()
        s.practice = false
        s.send("preview", ["scene": "idle"])
        let win = NSWindow(
          contentRect: CGRect(x: 0, y: 0, width: 512, height: 531),
          styleMask: [.titled, .closable], backing: .buffered, defer: false)
        win.contentView = NSHostingView(rootView: SettingsView(s: s))
        win.appearance = NSAppearance(named: .aqua)
        try await Task.sleep(for: .milliseconds(160))
        try draw([win], path("settings"))
        win.appearance = NSAppearance(named: .darkAqua)
        try await Task.sleep(for: .milliseconds(160))
        try draw([win], path("settings-dark"))
        for i in [1, 2] {
          win.contentView = NSHostingView(rootView: SettingsView(s: s, section: i))
          try await Task.sleep(for: .milliseconds(125))
          try draw([win], path(i == 1 ? "controls" : "privacy"))
        }
        s.expand()
        for folded in [true, false] {
          for _ in 0..<54 {
            s.refresh()
            bar.adjust(s)
            try await Task.sleep(for: .milliseconds(12))
          }
          try clickLogo(s, bar)
          guard s.folded == folded else { throw Failure.missingView }
        }
        print("NSHostingView hit test and two-way mouse clicks passed.")
        print("Rendered Mac UI states and 178 transition frames.")
        exit(0)
      } catch {
        print("Preview failed", error)
        exit(1)
      }
    }
  }
#endif
