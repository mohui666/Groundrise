import AVFoundation
import AppKit
import Combine
import Speech
import SwiftUI

struct DragHandle: NSViewRepresentable {
  class Handle: NSView {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    var start: CGPoint = .zero
    var origin: CGPoint = .zero
    var dragged = false
    override func mouseDown(with event: NSEvent) {
      dragged = false
      start = NSEvent.mouseLocation
      origin = window?.frame.origin ?? .zero
    }
    override func mouseDragged(with event: NSEvent) {
      let q = NSEvent.mouseLocation
      guard dragged || hypot(q.x - start.x, q.y - start.y) > 3 else { return }
      dragged = true
      window?.setFrameOrigin(.init(x: origin.x + q.x - start.x, y: origin.y + q.y - start.y))
    }
    override func mouseUp(with event: NSEvent) {
      if dragged { (window as? Bar)?.snap() } else { click?() }
    }
    var click: (() -> Void)?
  }
  var click: () -> Void
  func makeNSView(context: Context) -> Handle {
    let v = Handle()
    v.click = click
    return v
  }
  func updateNSView(_ nsView: Handle, context: Context) { nsView.click = click }
}

struct Strip: View {
  @ObservedObject var s: Session
  @State private var hover = false
  @State private var overLogo = false
  @FocusState var input: Bool
  private var a: Appearance { s.appearance }
  private var title: String {
    if s.held { return "已让你接管" }
    if !s.statusLine.isEmpty { return String(s.statusLine.prefix(26)) }
    return s.busy ? "正在查看画面" : "正在聆听"
  }
  func icon(_ name: String, _ hint: String, _ action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Image(systemName: name).font(.system(size: 15, weight: .medium)).frame(width: 25, height: 28)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain).help(hint).accessibilityLabel(hint)
  }
  func satellite(_ name: String, _ hint: String, _ action: @escaping () -> Void) -> some View {
    icon(name, hint, action).foregroundStyle(.white).frame(width: 26, height: 26).background(
      .black.opacity(0.65), in: Circle()
    )
    .overlay(Circle().stroke(.white.opacity(0.21), lineWidth: 0.7)).shadow(
      color: .black.opacity(0.14), radius: 3, y: 2)
  }
  var stop: some View {
    Button {
      s.stop()
    } label: {
      ZStack {
        Circle().fill(.white).frame(width: 24, height: 24)
        RoundedRectangle(cornerRadius: 2).fill(.black).frame(width: 9, height: 9)
      }
    }.buttonStyle(.plain).help("停止  Esc Esc").accessibilityLabel("停止")
  }
  var voice: some View {
    Button {
      s.microphone()
    } label: {
      HStack(spacing: 2) {
        ForEach(0..<5, id: \.self) { i in
          Capsule().fill(.white).frame(
            width: 2, height: CGFloat(3 + Double(s.audioLevel) * [5, 11, 16, 10, 6][i]))
        }
      }.frame(width: 23, height: 25).contentShape(Rectangle()).animation(
        .linear(duration: 0.08), value: s.audioLevel)
    }.buttonStyle(.plain).help("停止聆听  ⌘D").accessibilityLabel("停止聆听")
  }
  var field: some View {
    HStack(spacing: 4) {
      Color.clear.frame(width: 32).allowsHitTesting(false)
      TextField("控制电脑", text: $s.draft, prompt: Text("控制电脑").foregroundStyle(.white.opacity(0.78)))
        .textFieldStyle(.plain).font(.system(size: 15, weight: .medium)).focused($input).offset(
          x: (1 - a.text) * 10
        )
        .onSubmit { s.submit(s.draft) }
        .onChange(of: s.draft) { _, new in if !new.isEmpty && s.busy { s.cancel() } }
      if s.marked { icon("eraser", "清除标注") { s.clear() } }
      if !s.draft.trim.isEmpty {
        icon("arrow.up.circle.fill", "执行") { s.submit(s.draft) }.foregroundStyle(Color.orange)
      }
      if s.listening { voice } else { icon("mic", "语音输入  ⌘D") { s.microphone() } }
      if s.busy || s.listening { stop }
    }
    .environment(\.colorScheme, .dark).foregroundStyle(.white.opacity(0.94))
    .padding(.leading, 5).padding(.trailing, 10).frame(width: max(200, a.width), height: 42)
    .overlay(alignment: .bottom) { DragHandle(click: { s.expand() }).frame(width: 158, height: 5) }
    .scaleEffect(0.88 + 0.12 * a.text)
    .blur(radius: (1 - a.text) * 2.6)
    .opacity(a.text).allowsHitTesting(a.text > 0.54)
  }
  private func toggle() { if s.folded || s.compact { s.expand() } else { s.hide?() } }
  var strip: some View {
    ZStack {
      Glass(focused: input, sky: a.sky).frame(width: a.width, height: a.height)
      field.frame(width: max(1, a.width - 2), height: a.height).clipShape(Capsule())
      Sunrise(a: a, level: s.audioLevel)
        .scaleEffect(overLogo ? 1.055 : 1)
        .animation(.easeOut(duration: 0.13), value: overLogo)
        .frame(width: max(34, a.size), height: 40)
        .overlay(DragHandle(click: toggle))
        .onHover { overLogo = $0 }
        .help(s.folded || s.compact ? "点击展开，拖动可调整位置" : "点击收起，拖动可调整位置")
        .accessibilityElement(children: .ignore).accessibilityLabel(
          s.folded || s.compact ? "展开 Groundrise" : "停止并收起"
        )
        .accessibilityAddTraits(.isButton).accessibilityAction { toggle() }
        .offset(x: a.offset)
      if a.moving && a.phase > 0.02 && a.phase < 0.98 {
        Color.clear.frame(width: a.width, height: a.height).contentShape(Capsule()).onTapGesture {
          toggle()
        }
      }
      if !s.folded && (hover || !s.configured) && a.text > 0.1 {
        satellite("xmark", "停止并收起") { s.hide?() }.offset(x: -a.width / 2 - 21).opacity(a.text)
        satellite("gearshape", "设置  ⌘,") { s.settings?() }.offset(x: a.width / 2 + 21).opacity(
          a.text)
      }
      if s.folded && hover && a.sky > 0.9 {
        satellite("gearshape", "设置  ⌘,") { s.settings?() }.offset(x: 42)
      }
    }.frame(width: max(124, a.width + 78), height: 45)
      .contentShape(Rectangle()).onHover { hover = $0 }.animation(
        .easeOut(duration: 0.12), value: hover
      )
      .contextMenu {
        Button(s.folded ? "展开" : "收起") { if s.folded { s.expand() } else { s.hide?() } }
        Button("设置…") { s.settings?() }
        Button("清除标注") { s.clear() }
        Divider()
        Button("退出 Groundrise") { NSApp.terminate(nil) }
      }
  }
  var summary: some View {
    HStack(spacing: 8) {
      if s.listening { voice }
      Button(title) { s.expand() }.buttonStyle(.plain).lineLimit(1).font(
        .system(size: 13, weight: .medium))
      if !s.listening { icon("mic", "切换语音  ⌘D") { s.microphone() } }
      stop
    }.foregroundStyle(.white).padding(.leading, 11).padding(.trailing, 5).frame(height: 34)
      .background(Glass(focused: false)).opacity(a.sky).offset(y: 6 * (1 - a.sky))
  }
  var body: some View {
    VStack(spacing: 8) {
      VStack(spacing: 3) {
        strip
        if s.compact && !s.folded { summary }
      }.frame(height: s.practice && !s.folded ? 82 : nil, alignment: .top)
      if !s.folded {
        extras
      }
    }.padding(.vertical, 10).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
      .onAppear {
        s.focus = {
          s.panel?.makeKeyAndOrderFront(nil)
          DispatchQueue.main.async { input = true }
        }
      }
      .onChange(of: s.editing) { _, v in if !v { input = false } }
      .onChange(of: a.text) { _, opacity in
        if s.editing && opacity > 0.92 && s.panel?.isKeyWindow == true { input = true }
      }
      .onChange(of: s.draft) { _, _ in s.resize?() }
  }
  @ViewBuilder var extras: some View {
    if s.practice {
      AlbumView(album: s.album).frame(width: 482, height: 168)
      HStack {
        Text("练习相册").bold()
        Text("试试「圈出收藏」，再说「点它」")
        Spacer()
        Button("返回桌面") {
          s.stop()
          s.practice = false
        }
      }.font(.system(size: 12)).padding(10).frame(width: 482).background(
        .regularMaterial, in: Capsule())
    }
    if s.showRates && (s.busy || s.listening) {
      Text("本机更新 \(s.localFrames) 帧/秒   ·   已接收 \(s.uploadedFrames) 帧").monospacedDigit().font(
        .caption
      )
      .padding(.horizontal, 12).frame(height: 24).background(.regularMaterial, in: Capsule())
    }
    if s.allowLiveAudio {
      VStack(alignment: .leading, spacing: 10) {
        Label("开启实时共享", systemImage: "waveform").font(.headline)
        Text("实时模式会把麦克风声音和变化的屏幕画面发送到 OpenAI，按 API 用量计费。点停止或连按两次 Esc 可随时结束。").font(.system(size: 13))
          .fixedSize(horizontal: false, vertical: true)
        HStack {
          Button("取消") { s.allowLiveAudio = false }
          Spacer()
          Button("本机听写") {
            s.liveMode = false
            s.enableMicrophone()
          }
          Button("开始共享") { s.enableMicrophone() }.buttonStyle(.borderedProminent)
        }
      }.padding(16).frame(width: 370).background(
        .regularMaterial, in: RoundedRectangle(cornerRadius: 19))
    } else if !s.message.isEmpty {
      HStack(alignment: .top, spacing: 9) {
        ScrollView {
          Text(s.message).font(.system(size: 14)).textSelection(.enabled).fixedSize(
            horizontal: false, vertical: true
          ).frame(maxWidth: .infinity, alignment: .leading)
        }.frame(height: s.message.count > 46 ? 84 : 40)
        if !s.configured || (!s.practice && (!s.canSee || !s.canAct)) {
          Button("设置") { s.settings?() }
        }
        icon("xmark", "关闭") { s.send("closeReply") }
      }.padding(14).frame(width: 400).background(
        .regularMaterial, in: RoundedRectangle(cornerRadius: 17))
    }
  }
}
