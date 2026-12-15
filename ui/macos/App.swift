import AppKit
import Carbon.HIToolbox
import SwiftUI

@MainActor final class Bar: NSPanel {
  var position = 1
  var sizing = false
  override var canBecomeKey: Bool { true }
  override var canBecomeMain: Bool { false }
  init(_ s: Session) {
    super.init(
      contentRect: NSRect(x: 0, y: 0, width: 362, height: 76),
      styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    title = "Groundrise"
    isFloatingPanel = true
    level = .floating
    hidesOnDeactivate = false
    backgroundColor = .clear
    isOpaque = false
    hasShadow = false
    isReleasedWhenClosed = false
    collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
    let host = NSHostingView(rootView: Strip(s: s))
    host.sizingOptions = []
    contentView = host
    s.panel = self
    s.marks.panel = self
    s.resize = { [weak self, weak s] in
      guard let self, !self.sizing else { return }
      self.sizing = true
      DispatchQueue.main.async {
        self.sizing = false
        if let s { self.adjust(s) }
      }
    }
  }
  func adjust(_ s: Session) {
    var h: CGFloat = s.compact || s.practice ? 108 : 70
    var w: CGFloat = max(128, s.appearance.width + 86)
    if s.folded {
      h = 68
    } else {
      if s.compact { w = max(w, 306) }
      if s.allowLiveAudio {
        h += 178
        w = max(w, 414)
      } else if !s.message.isEmpty {
        h += s.message.count > 46 ? 127 : 81
        w = max(w, 440)
      }
      if s.showRates && (s.busy || s.listening) {
        h += 32
        w = max(w, 344)
      }
      if s.practice {
        h += 236
        w = 516
      }
    }
    let visible = (screen ?? NSScreen.main)?.visibleFrame ?? .zero
    let x =
      position == 0 ? visible.minX + 5 : position == 2 ? visible.maxX - w - 5 : visible.midX - w / 2
    setFrame(CGRect(x: x.rounded(), y: visible.maxY - h, width: w, height: h), display: true)
  }
  func snap() {
    guard let screen else { return }
    let r = screen.visibleFrame
    let fraction = (frame.midX - r.minX) / r.width
    position = fraction < 0.32 ? 0 : fraction > 0.68 ? 2 : 1
    let x =
      position == 0
      ? r.minX + 5 : position == 2 ? r.maxX - frame.width - 5 : r.midX - frame.width / 2
    setFrameOrigin(CGPoint(x: x, y: r.maxY - frame.height))
  }
}

final class Hotkey {
  static let names = ["⌃ 空格", "⌃⌥ 空格", "⌥⇧ 空格", "⌃⇧ G", "⌘⇧ G", "⌃⌥ G", "⌃⌥ S", "⌘⇧ S"]
  private var ref: EventHotKeyRef?
  var invoke: (() -> Void)?
  init() {
    var spec = EventTypeSpec(
      eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
    InstallEventHandler(
      GetApplicationEventTarget(),
      { _, event, ctx in
        guard let ctx, let event else { return OSStatus(eventNotHandledErr) }
        var key = EventHotKeyID()
        GetEventParameter(
          event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
          MemoryLayout<EventHotKeyID>.size, nil, &key)
        guard key.signature == 0x4752_5345 else { return OSStatus(eventNotHandledErr) }
        Unmanaged<Hotkey>.fromOpaque(ctx).takeUnretainedValue().invoke?()
        return noErr
      }, 1, &spec, Unmanaged.passUnretained(self).toOpaque(), nil)
  }
  func bind(_ n: Int) -> Bool {
    if let ref {
      UnregisterEventHotKey(ref)
      self.ref = nil
    }
    let codes = [
      kVK_Space, kVK_Space, kVK_Space, kVK_ANSI_G, kVK_ANSI_G, kVK_ANSI_G, kVK_ANSI_S, kVK_ANSI_S,
    ]
    let masks = [
      controlKey, controlKey | optionKey, optionKey | shiftKey, controlKey | shiftKey,
      cmdKey | shiftKey, controlKey | optionKey, controlKey | optionKey, cmdKey | shiftKey,
    ]
    guard codes.indices.contains(n) else { return false }
    return RegisterEventHotKey(
      UInt32(codes[n]), UInt32(masks[n]), EventHotKeyID(signature: 0x4752_5345, id: 1),
      GetApplicationEventTarget(), 0, &ref) == noErr
  }
}

@MainActor final class Main: NSObject, NSApplicationDelegate {
  let s = Session()
  var panel: Bar!
  var preferences: NSWindow?
  var key: Hotkey!
  var global: Any?, local: Any?
  var lastHover = Date.distantPast
  var checkFirstRun = true
  var prev: NSRunningApplication?
  var hoverTimer: Timer?
  static func launch() -> Int32 {
    let args = CommandLine.arguments
    let preview = args.contains("--preview-ui")
    if !preview
      && NSRunningApplication.runningApplications(withBundleIdentifier: "io.mohui666.Groundrise")
        .contains(where: {
          $0.processIdentifier != getpid() && $0.bundleURL == Bundle.main.bundleURL
        })
    {
      let action =
        args.contains("settings") || args.contains("--settings")
        ? "settings" : (args.contains("practice") || args.contains("--practice") ? "practice" : "show")
      DistributedNotificationCenter.default().postNotificationName(
        NSNotification.Name("io.mohui666.Groundrise." + action), object: nil, userInfo: nil,
        deliverImmediately: true)
      return 0
    }
    let app = NSApplication.shared
    let delegate = Main()
    app.delegate = delegate
    app.setActivationPolicy(preview ? .prohibited : .regular)
    withExtendedLifetime(delegate) { app.run() }
    return 0
  }
  func applicationWillFinishLaunching(_ notification: Notification) {
    prev = NSWorkspace.shared.frontmostApplication
  }
  func applicationDidFinishLaunching(_ notification: Notification) {
    let args = CommandLine.arguments
    panel = Bar(s)
    s.hide = { [weak self] in self?.dismiss() }
    s.settings = { [weak self] in self?.showSettings() }
    s.practice = args.contains("--practice") || args.contains("practice")
    menu()
    panel.adjust(s)
    if s.preview {
      #if GR_PREVIEW
        Task { @MainActor in await Preview.render(s) }
      #else
        NSApp.terminate(nil)
      #endif
      return
    }
    s.configure(0)
    for (key, action) in [
      ("practice", #selector(openPractice)), ("settings", #selector(showSettings)),
      ("show", #selector(show)),
    ] {
      DistributedNotificationCenter.default().addObserver(
        self, selector: action, name: NSNotification.Name("io.mohui666.Groundrise." + key),
        object: nil)
    }
    key = Hotkey()
    key.invoke = { [weak self] in self?.toggle() }
    s.bindKey = { [weak self] in
      guard let self else { return }
      if !self.key.bind(self.s.shortcut) {
        self.s.message = "快捷键已被占用，请在设置里换一个。"
      } else {
        self.s.message = ""
      }
    }
    s.bindKey?()
    let mask: NSEvent.EventTypeMask = [
      .keyDown, .leftMouseDown, .leftMouseDragged, .rightMouseDown, .scrollWheel,
    ]
    global = NSEvent.addGlobalMonitorForEvents(matching: mask) { [weak self] e in self?.event(e) }
    local = NSEvent.addLocalMonitorForEvents(matching: mask) { [weak self] e in
      guard let self else { return e }
      if e.type == .keyDown && e.window == self.panel && e.modifierFlags.contains(.command) {
        if e.keyCode == 2 {
          self.s.microphone()
          return nil
        }
        if e.keyCode == 43 {
          self.showSettings()
          return nil
        }
        if e.keyCode == 13 {
          self.dismiss()
          return nil
        }
      }
      if e.type == .keyDown && e.keyCode == 53 { self.event(e) }
      return e
    }
    let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in
      MainActor.assumeIsolated { self?.update() }
    }
    RunLoop.main.add(timer, forMode: .common)
    hoverTimer = timer
    DispatchQueue.main.async {
      if args.contains("--settings") || args.contains("settings") {
        self.checkFirstRun = false
        self.showSettings()
      } else {
        self.show()
      }
    }
  }
  var lastUpdate = Date.distantPast
  func update() {
    let live = s.appearance.moving || s.busy || s.listening
    if !live && Date().timeIntervalSince(lastUpdate) < 0.035 { return }
    lastUpdate = Date()
    s.refresh()
    if checkFirstRun && !s.configBusy && s.api != "检查中" {
      checkFirstRun = false
      if !s.configured && !s.practice { showSettings() }
    }
    if Date().timeIntervalSince(lastHover) > 0.08 {
      s.marks.checkHover()
      lastHover = Date()
    }
  }
  func event(_ e: NSEvent) {
    guard panel.isVisible, e.cgEvent?.getIntegerValueField(.eventSourceUserData) != 0x4752_5345
    else { return }
    if e.type == .keyDown && e.keyCode == 53 && !e.isARepeat {
      s.send("escape")
    } else if e.type == .keyDown && e.keyCode == 2 && e.modifierFlags.contains(.command)
      && s.listening
    {
      s.microphone()
    } else if e.type != .mouseMoved {
      s.takeover()
    }
  }
  @objc func show() {
    if NSApp.isActive {
      if let prev, prev.processIdentifier != getpid(), !prev.isTerminated {
        prev.activate(options: [])
      } else {
        NSApp.deactivate()
      }
    }
    panel.orderFrontRegardless()
    panel.makeKey()
    s.expand()
  }
  @objc func toggle() { if panel.isVisible && !s.folded { dismiss() } else { show() } }
  func dismiss() { s.fold() }
  @objc func showSettings() {
    if NSWorkspace.shared.frontmostApplication?.processIdentifier != getpid() {
      prev = NSWorkspace.shared.frontmostApplication
    }
    s.stop()
    if preferences == nil {
      let w = NSWindow(
        contentRect: CGRect(
          x: 0, y: 0, width: 512, height: min(531, (NSScreen.main?.visibleFrame.height ?? 810) - 60)
        ), styleMask: [.titled, .closable], backing: .buffered, defer: false)
      w.title = "Groundrise 设置"
      w.isReleasedWhenClosed = false
      w.contentView = NSHostingView(rootView: SettingsView(s: s))
      w.isMovableByWindowBackground = true
      w.center()
      preferences = w
      NotificationCenter.default.addObserver(
        self, selector: #selector(back), name: NSWindow.willCloseNotification, object: w)
    }
    if !s.configBusy { s.configure(0) }
    panel.orderOut(nil)
    NSApp.activate(ignoringOtherApps: true)
    preferences?.makeKeyAndOrderFront(nil)
  }
  @objc func back() { DispatchQueue.main.async { self.show() } }
  @objc func openPractice() {
    s.stop()
    s.practice = true
    show()
  }
  @objc func practice() {
    s.stop()
    s.practice.toggle()
    show()
  }
  @objc func quit() { NSApp.terminate(nil) }
  @objc func stop() { s.stop() }
  @objc func mic() { s.microphone() }
  @objc func feedback() {
    let panel = NSSavePanel()
    panel.nameFieldStringValue = "Groundrise-feedback.txt"
    let field = NSTextField(frame: CGRect(x: 0, y: 0, width: 330, height: 56))
    field.placeholderString = "你遇到了什么问题？"
    panel.accessoryView = field
    panel.prompt = "保存反馈"
    if panel.runModal() == .OK, let url = panel.url {
      try? field.stringValue.write(to: url, atomically: true, encoding: .utf8)
    }
  }
  func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
    let menu = NSMenu()
    for (title, sel) in [
      ("显示或收起", #selector(toggle)), ("停止", #selector(stop)), ("设置…", #selector(showSettings)),
      ("记录反馈…", #selector(feedback)),
    ] { menu.addItem(withTitle: title, action: sel, keyEquivalent: "").target = self }
    return menu
  }
  func menu() {
    let root = NSMenu()
    let app = NSMenu()
    let edit = NSMenu(title: "编辑")
    let m = root.addItem(withTitle: "Groundrise", action: nil, keyEquivalent: "")
    m.submenu = app
    for (title, sel, k) in [
      ("设置…", #selector(showSettings), ","), ("语音与打字", #selector(mic), "d"),
      ("练习相册", #selector(practice), ""), ("停止", #selector(stop), ""),
      ("收起", #selector(toggle), "w"), ("退出 Groundrise", #selector(quit), "q"),
    ] { app.addItem(withTitle: title, action: sel, keyEquivalent: k).target = self }
    root.addItem(withTitle: "编辑", action: nil, keyEquivalent: "").submenu = edit
    for (name, action, k) in [
      ("撤销", "undo:", "z"), ("剪切", "cut:", "x"), ("复制", "copy:", "c"), ("粘贴", "paste:", "v"),
      ("全选", "selectAll:", "a"),
    ] { edit.addItem(withTitle: name, action: Selector(action), keyEquivalent: k) }
    NSApp.mainMenu = root
  }
  func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool
  {
    if preferences?.isVisible != true { show() }
    return true
  }
  func applicationWillTerminate(_ notification: Notification) {
    s.stop()
    hoverTimer?.invalidate()
  }
}

@_cdecl("groundrise_ui_run") public func runApp() -> Int32 {
  MainActor.assumeIsolated { Main.launch() }
}
