import AppKit
import SwiftUI

extension String { var trim: String { trimmingCharacters(in: .whitespacesAndNewlines) } }
extension CGRect {
  var flipped: CGRect {
    CGRect(
      x: minX, y: (NSScreen.screens.first?.frame.height ?? 0) - maxY, width: width, height: height)
  }
  var wire: [String: Double] { ["x": minX, "y": minY, "w": width, "h": height] }
}

struct WireRect: Codable, Hashable {
  let x, y, w, h: Double
  var rect: CGRect { CGRect(x: x, y: y, width: w, height: h) }
}
struct WirePoint: Decodable {
  let x, y: Double
  var point: CGPoint { CGPoint(x: x, y: y) }
}
struct WindowBinding: Identifiable, Codable, Hashable {
  let id: UInt64
  let pid: Int32
  let title: String
  let bounds: WireRect
  static func == (a: Self, b: Self) -> Bool {
    a.id == b.id && a.pid == b.pid && a.bounds == b.bounds
  }
  func hash(into hasher: inout Hasher) {
    hasher.combine(id)
    hasher.combine(pid)
  }
}
struct GuideLayout: Decodable {
  private let targetValue, cardValue: WireRect
  private let startValue, tipValue, bendValue: WirePoint
  enum CodingKeys: String, CodingKey {
    case targetValue = "target"
    case cardValue = "card"
    case startValue = "start"
    case tipValue = "tip"
    case bendValue = "bend"
  }
  var target: CGRect { targetValue.rect }
  var card: CGRect { cardValue.rect }
  var start: CGPoint { startValue.point }
  var tip: CGPoint { tipValue.point }
  var control: CGPoint { bendValue.point }
  var union: CGRect {
    target.union(card).union(CGRect(origin: control, size: CGSize(width: 1, height: 1))).insetBy(
      dx: -18, dy: -18)
  }
}
enum Verb: String, Decodable { case move, arrow, circle, box, note }
struct Badge: Decodable {
  var id: UInt64, shape: Verb, title: String, caption: String, number: Int?, layout: GuideLayout
}
struct Indicator: Decodable { let point: WirePoint, pressed: Bool, system: Bool }
struct Appearance: Decodable, Equatable {
  var width = 282.0, height = 42.0, text = 1.0, sky = 0.0, sun = 1.0, offset = -118.0,
    reflection = 1.0, size = 23.0, phase = 0.0
  var minimized = false, moving = false
}
struct ViewState: Decodable {
  let appearance: Appearance
  struct State: Decodable {
    let busy, listening, connected: Bool
    let message, summary: String
    let level: Float
    let received: UInt64
  }
  let status: State
  let held, practice, visible, configured, configBusy, configError: Bool
  let album: Int
  let pointer: Indicator?
  let cards: [Badge]
  let generation: UInt64
  let relocate: Int?
  let fps: UInt64
  let api, configMessage: String
}

@MainActor final class Album: NSView {
  var activate: ((CGPoint) -> Void)?
  private var photo: NSImage?
  var index = 0 { didSet { if oldValue != index { loadImage() } } }
  override var isFlipped: Bool { true }
  init() {
    super.init(frame: CGRect(x: 0, y: 0, width: 482, height: 168))
    loadImage()
  }
  required init?(coder: NSCoder) { return nil }
  private func loadImage() {
    let base = Bundle.main.resourceURL?.appendingPathComponent("album")
    let url = base?.appendingPathComponent("\(index).png")
    photo = url.flatMap(NSImage.init(contentsOf:))
    if photo == nil { photo = NSImage(contentsOfFile: "assets/album/\(index).png") }
    needsDisplay = true
  }
  override func draw(_ dirtyRect: NSRect) {
    photo?.draw(
      in: bounds, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil
    )
  }
  override func mouseUp(with event: NSEvent) {
    activate?(convert(event.locationInWindow, from: nil))
  }
}
struct AlbumView: NSViewRepresentable {
  let album: Album
  func makeNSView(context: Context) -> Album { album }
  func updateNSView(_ nsView: Album, context: Context) {}
}

// Observable presentation only. Rust owns sessions, tracking, input, layout,
// speech, device control, cancellation and credential transactions.
@MainActor final class Session: ObservableObject {
  let album = Album(), marks = Marks()
  weak var panel: Bar?
  var resize: (() -> Void)?, hide: (() -> Void)?, settings: (() -> Void)?, bindKey: (() -> Void)?,
    focus: (() -> Void)?
  let preview = CommandLine.arguments.contains("--preview-ui")
  @Published var appearance = Appearance()
  @Published var draft = ""
  @Published var editing = true { didSet { if editing != oldValue { resize?() } } }
  @Published var allowLiveAudio = false { didSet { resize?() } }
  @Published private(set) var busy = false
  @Published private(set) var listening = false
  @Published private(set) var held = false
  @Published private(set) var marked = false
  @Published private(set) var audioLevel: Float = 0
  @Published private(set) var statusLine = ""
  @Published private(set) var localFrames: UInt64 = 0
  @Published private(set) var uploadedFrames: UInt64 = 0
  @Published var message = "" { didSet { if oldValue != message { resize?() } } }
  @Published var api = "检查中"
  @Published var apiMessage = ""
  @Published var configured = false
  @Published var configBusy = false
  @Published var configError = false
  @Published var practice = false {
    didSet {
      if !syncing && practice != oldValue {
        if practice { selected = nil }
        send("practice", ["enabled": practice])
        resize?()
      }
    }
  }
  @Published var selected: WindowBinding? {
    didSet {
      if !syncing && selected != oldValue {
        let window: Any =
          selected.flatMap { try? JSONEncoder().encode($0) }.flatMap {
            try? JSONSerialization.jsonObject(with: $0)
          } ?? NSNull()
        send("target", ["window": window])
      }
    }
  }
  @Published var speed = 1 { didSet { saveSettings() } }
  @Published var fast = false { didSet { saveSettings() } }
  @Published var liveMode = true { didSet { saveSettings() } }
  @Published var showRates = false {
    didSet {
      saveSettings()
      resize?()
    }
  }
  @Published var systemPointer = false { didSet { saveSettings() } }
  @Published var preference = "" { didSet { saveSettings() } }
  @Published var shortcut = 0 {
    didSet {
      saveSettings()
      bindKey?()
    }
  }
  private var consent = false
  private var syncing = false
  private var lastGeneration: UInt64?
  private var lastFrame: CGRect?
  private var lastAlbum: CGRect?
  private var lastDisplay: CGRect?
  private var lastView = Data()
  var compact: Bool { !editing && (listening || busy) }
  var folded: Bool { appearance.minimized }
  var canSee: Bool { practice || CGPreflightScreenCaptureAccess() }
  var canAct: Bool { practice || AXIsProcessTrusted() }
  init() {
    syncing = true
    let defaults = UserDefaults.standard
    if !preview {
      liveMode = defaults.object(forKey: "liveMode") as? Bool ?? true
      showRates = defaults.bool(forKey: "showRates")
      speed = min(2, max(0, defaults.object(forKey: "speed") as? Int ?? 1))
      fast = defaults.bool(forKey: "fast")
      preference = defaults.string(forKey: "preference") ?? ""
      shortcut = min(7, max(0, defaults.integer(forKey: "shortcut")))
      consent = defaults.bool(forKey: "liveVoiceConsent")
    }
    syncing = false
    album.activate = { [weak self] p in self?.send("tap", ["x": p.x, "y": p.y]) }
    marks.remove = { [weak self] id in self?.send("remove", ["id": id]) }
    saveSettings()
  }
  private func saveSettings() {
    guard !syncing else { return }
    if !preview {
      let store = UserDefaults.standard
      for (name, value) in [
        "liveMode": liveMode, "showRates": showRates, "speed": speed, "fast": fast,
        "preference": preference, "shortcut": shortcut, "liveVoiceConsent": consent,
      ] as [String: Any] {
        store.set(value, forKey: name)
      }
    }
    send(
      "settings",
      [
        "value": [
          "local": !liveMode, "fast": fast, "rates": showRates, "speed": speed,
          "preference": preference, "system": systemPointer, "shortcut": shortcut,
          "consent": consent,
        ]
      ])
  }
  private func call(_ op: String, _ payload: [String: Any] = [:]) -> Data? {
    var request = payload
    request["op"] = op
    guard let data = try? JSONSerialization.data(withJSONObject: request),
      let result = String(decoding: data, as: UTF8.self).withCString({ gr_call($0) })
    else { return nil }
    defer { gr_release(result) }
    return Data(bytes: result, count: strlen(result))
  }
  func send(_ op: String, _ payload: [String: Any] = [:]) {
    guard let data = call(op, payload), data != lastView else { return }
    guard let v = try? JSONDecoder().decode(ViewState.self, from: data) else { return }
    lastView = data
    syncing = true
    defer { syncing = false }
    if appearance != v.appearance {
      appearance = v.appearance
      resize?()
    }
    let state = v.status
    let resizeNeeded =
      busy != state.busy || listening != state.listening || practice != v.practice
      || statusLine.isEmpty != state.summary.isEmpty
    if practice != v.practice { practice = v.practice }
    if busy != state.busy { busy = state.busy }
    if listening != state.listening { listening = state.listening }
    if message != state.message { message = state.message }
    if statusLine != state.summary { statusLine = state.summary }
    if held != v.held { held = v.held }
    if localFrames != v.fps { localFrames = v.fps }
    if uploadedFrames != state.received { uploadedFrames = state.received }
    if audioLevel != state.level { audioLevel = state.level }
    if api != v.api { api = v.api }
    if configured != v.configured { configured = v.configured }
    if configBusy != v.configBusy { configBusy = v.configBusy }
    if configError != v.configError { configError = v.configError }
    if apiMessage != v.configMessage { apiMessage = v.configMessage }
    album.index = v.album
    if let position = v.relocate {
      panel?.position = position
      resize?()
    }
    if lastGeneration != v.generation {
      lastGeneration = v.generation
      marked = !v.cards.isEmpty
      marks.present(v.cards, visible: v.visible, preview: preview)
    }
    marks.indicate(v.visible && !preview ? v.pointer : nil)
    if resizeNeeded { resize?() }
  }
  func refresh() {
    guard let panel else { return }
    let a =
      album.window.map { $0.convertToScreen(album.convert(album.bounds, to: nil)).flipped }
      ?? CGRect(x: 0, y: 0, width: 482, height: 168)
    let frame = panel.frame.flipped
    let display = (panel.screen ?? NSScreen.main)?.visibleFrame.flipped ?? frame
    var args: [String: Any] = [
      "long": draft.count > 18,
      "reduced": NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
    ]
    if frame != lastFrame || a != lastAlbum || display != lastDisplay {
      lastFrame = frame
      lastAlbum = a
      lastDisplay = display
      args["surface"] = ["display": display.wire, "panel": frame.wire, "album": a.wire]
    }
    send("tick", args)
  }
  func windows() -> [WindowBinding] {
    guard !preview, let response = call("windows") else { return [] }
    return (try? JSONDecoder().decode([WindowBinding].self, from: response)) ?? []
  }
  func configure(_ action: Int32, _ candidate: String = "") {
    guard !preview else { return }
    candidate.withCString { gr_key(action, $0) }
    refresh()
  }
  func fold() {
    allowLiveAudio = false
    editing = false
    panel?.resignKey()
    send("fold")
    refresh()
  }
  func expand() {
    editing = true
    send("expand")
    refresh()
    if !preview {
      panel?.makeKeyAndOrderFront(nil)
      focus?()
    }
  }
  func stop() {
    send("stop")
    allowLiveAudio = false
    editing = true
  }
  func clear() { send("clear") }
  func cancel() { send("cancel") }
  func takeover() { send("manual") }
  func submit(_ prompt: String) {
    guard !prompt.trim.isEmpty else { return }
    guard configured else {
      settings?()
      return
    }
    draft = ""
    editing = false
    panel?.resignKey()
    send("submit", ["text": prompt])
  }
  func microphone() {
    guard configured else {
      settings?()
      return
    }
    if listening {
      send("mic")
      editing = true
      focus?()
      return
    }
    if liveMode && !consent {
      allowLiveAudio = true
      return
    }
    enableMicrophone()
  }
  func enableMicrophone() {
    if allowLiveAudio && liveMode {
      consent = true
      saveSettings()
    }
    allowLiveAudio = false
    editing = false
    panel?.resignKey()
    send("mic")
  }
}
