import AVFoundation
import AppKit
import Speech
import SwiftUI

struct SettingsView: View {
  @ObservedObject var s: Session
  @State private var key = ""
  @State private var removing = false
  @State private var section: Int
  init(s: Session, section: Int = 0) {
    self.s = s
    _section = State(initialValue: section)
  }
  @State private var screen = false
  @State private var access = false
  @State private var audio = false
  @State private var speech = false
  @State private var windows = [WindowBinding]()
  @Environment(\.colorScheme) private var mode
  private let refresh = Timer.publish(every: 1, on: .main, in: .common).autoconnect()
  private let labels = ["连接", "操作", "权限"]
  private let icons = ["key.horizontal", "cursorarrow.motionlines", "hand.raised"]
  var fill: Color { mode == .dark ? Color.white.opacity(0.055) : .white.opacity(0.88) }
  private func update() {
    screen = CGPreflightScreenCaptureAccess()
    access = AXIsProcessTrusted()
    audio = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
    speech = SFSpeechRecognizer.authorizationStatus() == .authorized
  }
  func privacy(_ name: String) {
    if let url = URL(
      string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + name)
    {
      NSWorkspace.shared.open(url)
    }
  }
  @ViewBuilder func card<Content: View>(gap: CGFloat = 15, @ViewBuilder _ content: () -> Content)
    -> some View
  {
    VStack(alignment: .leading, spacing: gap, content: content).padding(18).frame(
      maxWidth: .infinity, alignment: .leading
    )
    .background(fill, in: RoundedRectangle(cornerRadius: 19, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 19, style: .continuous).stroke(
        .primary.opacity(0.075), lineWidth: 0.75)
    )
    .shadow(color: .black.opacity(0.04), radius: 6, y: 3)
  }
  var header: some View {
    HStack(spacing: 13) {
      Image(nsImage: Brand.icon).resizable().interpolation(.high).frame(width: 46, height: 46)
        .shadow(color: .orange.opacity(0.17), radius: 7, y: 3)
      VStack(alignment: .leading, spacing: 2) {
        Text("Groundrise").font(.system(size: 23, weight: .bold, design: .rounded)).tracking(-0.5)
        Text("实时桌面助手").font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
      }
      Spacer()
      HStack(spacing: 7) {
        Circle().fill(s.configured ? Color.mint : Color.orange).frame(width: 7, height: 7)
        Text(s.api).font(.system(size: 12, weight: .medium))
      }.padding(.horizontal, 12).padding(.vertical, 7).background(fill, in: Capsule())
    }
  }
  var tabs: some View {
    HStack(spacing: 4) {
      ForEach(labels.indices, id: \.self) { i in
        Button {
          withAnimation(.snappy(duration: 0.22)) { section = i }
          if i == 1 { windows = s.windows() }
        } label: {
          Label(labels[i], systemImage: icons[i]).font(.system(size: 13, weight: .semibold))
            .frame(maxWidth: .infinity, minHeight: 32)
            .foregroundStyle(section == i ? Color.primary : .secondary)
            .background(
              section == i ? Color(nsColor: .controlBackgroundColor) : .clear, in: Capsule()
            )
            .contentShape(Capsule())
        }.buttonStyle(.plain)
      }
    }.padding(4).background(.primary.opacity(0.055), in: Capsule())
  }
  var connection: some View {
    VStack(alignment: .leading, spacing: 13) {
      card {
        HStack {
          Text("OpenAI API Key").font(.system(size: 16, weight: .semibold))
          Spacer()
          if let url = URL(string: "https://platform.openai.com/api-keys") {
            Link("获取密钥 ↗", destination: url).font(.system(size: 12, weight: .medium))
          }
        }
        HStack(spacing: 10) {
          Image(systemName: "lock.fill").foregroundStyle(.secondary)
          SecureField(s.configured ? "已保存。输入新密钥可替换" : "粘贴你的 API Key", text: $key)
            .textFieldStyle(.plain).font(.system(size: 14))
            .onSubmit { if !key.trim.isEmpty && !s.configBusy { save() } }
          if !key.isEmpty {
            Button {
              key = ""
            } label: {
              Image(systemName: "xmark.circle.fill")
            }.buttonStyle(.plain).foregroundStyle(.secondary)
          }
        }.padding(.horizontal, 13).frame(height: 43).background(
          .primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 12))
        HStack(spacing: 10) {
          Button("测试连接") { s.configure(1, key) }.disabled(
            s.configBusy || (!s.configured && key.trim.isEmpty))
          if s.configured {
            Button("移除", role: .destructive) { removing = true }.buttonStyle(.plain)
              .foregroundStyle(.red).disabled(s.configBusy)
          }
          Spacer()
          if s.configBusy { ProgressView().controlSize(.small) }
          Button("验证并保存") { save() }.buttonStyle(.borderedProminent).disabled(
            key.trim.isEmpty || s.configBusy)
        }.controlSize(.large)
        if !s.apiMessage.isEmpty {
          HStack {
            Text(s.apiMessage).font(.system(size: 12)).foregroundStyle(
              s.configError ? Color.orange : .secondary
            ).fixedSize(horizontal: false, vertical: true)
            if s.configError && s.apiMessage.contains("钥匙串") { Button("连接钥匙串") { s.configure(3) } }
          }
        }
      }
      card {
        HStack(spacing: 9) {
          Image(systemName: "waveform").foregroundStyle(.orange)
          Text("OpenAI Realtime").bold()
          Spacer()
          Text("2.1").monospacedDigit().foregroundStyle(.secondary)
        }
        Text("密钥存入 Mac 登录钥匙串。测试只建立连接，不会发送屏幕或麦克风内容。使用模型时按你的 API 用量计费。")
          .font(.system(size: 12)).foregroundStyle(.secondary).lineSpacing(3).fixedSize(
            horizontal: false, vertical: true)
      }
    }.confirmationDialog("从本机移除 API Key？", isPresented: $removing, titleVisibility: .visible) {
      Button("移除密钥", role: .destructive) {
        key = ""
        s.configure(4)
      }
      Button("取消", role: .cancel) {}
    }
  }
  private func save() {
    s.configure(2, key)
    key = ""
  }
  func rowSetting<Content: View>(_ title: String, @ViewBuilder _ value: () -> Content) -> some View
  {
    HStack(spacing: 12) {
      Text(title).frame(width: 83, alignment: .leading)
      Spacer(minLength: 0)
      value().labelsHidden()
    }
  }
  var controls: some View {
    VStack(spacing: 13) {
      card(gap: 9) {
        rowSetting("语音输入") {
          Picker("语音输入", selection: $s.liveMode) {
            Text("实时语音").tag(true)
            Text("本机听写").tag(false)
          }.pickerStyle(.segmented)
        }
        rowSetting("唤起或收起") {
          Picker("唤起或收起", selection: $s.shortcut) {
            ForEach(Hotkey.names.indices, id: \.self) { i in Text(Hotkey.names[i]).tag(i) }
          }
        }
        rowSetting("操作速度") {
          Picker("操作速度", selection: $s.speed) {
            Text("慢速").tag(0)
            Text("平衡").tag(1)
            Text("快速").tag(2)
          }.pickerStyle(.segmented)
        }
        rowSetting("模型速度") {
          Picker("模型速度", selection: $s.fast) {
            Text("默认").tag(false)
            Text("最快").tag(true)
          }.pickerStyle(.segmented)
        }
        if !s.practice {
          rowSetting("鼠标") {
            Picker("鼠标", selection: $s.systemPointer) {
              Text("独立指针").tag(false)
              Text("系统鼠标").tag(true)
            }.pickerStyle(.segmented)
          }
          rowSetting("共享范围") {
            Picker("共享范围", selection: $s.selected) {
              Text("整个显示器").tag(WindowBinding?.none)
              if let w = s.selected, !windows.contains(w) { Text("原窗口不可用").tag(Optional(w)) }
              ForEach(windows) { w in Text(w.title).lineLimit(1).tag(Optional(w)) }
            }
            Button {
              windows = s.windows()
            } label: {
              Image(systemName: "arrow.clockwise")
            }.help("刷新窗口列表")
          }
        }
        HStack {
          Text("显示屏幕更新与模型接收帧数")
          Spacer()
          Toggle("显示帧数", isOn: $s.showRates).labelsHidden().toggleStyle(.switch).controlSize(.small)
        }
        TextField("自定义指令", text: $s.preference, prompt: Text("例如，回答请尽量简短"), axis: .vertical)
          .lineLimit(1...4).textFieldStyle(.roundedBorder)
      }
      Text(s.systemPointer ? "使用系统鼠标时请保持目标窗口在前台。" : "独立指针优先使用辅助功能。部分应用需要切到前台才能响应。").font(.footnote)
        .foregroundStyle(.secondary)
    }
  }
  func row(_ icon: String, _ name: String, _ yes: Bool, _ request: @escaping () -> Void)
    -> some View
  {
    HStack {
      Label(name, systemImage: icon)
      Spacer()
      if yes {
        Label("已允许", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
      } else {
        Button("允许…", action: request)
      }
    }.frame(minHeight: 29)
  }
  var permissions: some View {
    VStack(alignment: .leading, spacing: 13) {
      card {
        row("display", "屏幕录制", screen) {
          if !CGRequestScreenCaptureAccess() { privacy("ScreenCapture") }
        }
        row("cursorarrow.motionlines", "辅助功能", access) {
          _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
          privacy("Accessibility")
        }
        row("mic", "麦克风", audio) {
          if AVCaptureDevice.authorizationStatus(for: .audio) == .denied {
            privacy("Microphone")
          } else {
            AVCaptureDevice.requestAccess(for: .audio) { _ in }
          }
        }
        row("waveform", "本机语音识别", speech) {
          if SFSpeechRecognizer.authorizationStatus() == .denied {
            privacy("SpeechRecognition")
          } else {
            SFSpeechRecognizer.requestAuthorization { _ in }
          }
        }
      }
      Text("实时语音会发送音频和共享范围内变化的画面。本机听写只发送转写文字和画面。练习相册只共享内置相册。")
        .font(.callout).foregroundStyle(.secondary).lineSpacing(4).fixedSize(
          horizontal: false, vertical: true)
    }
  }
  var body: some View {
    VStack(spacing: 17) {
      header
      tabs
      ScrollView {
        Group {
          switch section {
          case 1: controls
          case 2: permissions
          default: connection
          }
        }
        .padding(.horizontal, 2).padding(.bottom, 10)
      }.scrollIndicators(.automatic)
      HStack {
        Button(s.practice ? "返回桌面" : "打开练习相册") {
          s.stop()
          s.practice.toggle()
          NSApp.keyWindow?.close()
        }
        Spacer()
        Text("连按两次 Esc 停止").font(.caption).foregroundStyle(.secondary)
        Button("完成") {
          key = ""
          NSApp.keyWindow?.close()
        }.keyboardShortcut(.defaultAction)
      }.controlSize(.large)
    }
    .padding(23).frame(
      width: 512, height: min(531, (NSScreen.main?.visibleFrame.height ?? 800) - 60)
    )
    .background(
      LinearGradient(
        colors: [
          Color.orange.opacity(mode == .dark ? 0.13 : 0.09), Color.clear, Color.pink.opacity(0.038),
        ], startPoint: .topLeading, endPoint: .bottomTrailing)
    )
    .background(Color(nsColor: .windowBackgroundColor))
    .onAppear { if !s.preview { update() } }.onReceive(refresh) { _ in
      if section == 2 && !s.preview { update() }
    }
    .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { event in
      if let w = event.object as? NSWindow, w.title == "Groundrise 设置" {
        key = ""
        section = 0
      }
    }
  }
}
