import Combine
import SwiftUI
import AppKit
import Speech
import AVFoundation

struct Glow:View {
    let active:Bool
    var body:some View {
        TimelineView(.animation(minimumInterval:1.0/30,paused:!active)){ context in
            let time=context.date.timeIntervalSinceReferenceDate
            ZStack {
                Circle().fill(AngularGradient(colors:[.cyan,.blue,.indigo,.cyan,.white,.cyan],center:.center))
                    .rotationEffect(.radians(time*2)).blur(radius:4).opacity(0.8)
                Circle().fill(RadialGradient(colors:[Color(red:0.2,green:0.59,blue:0.99),Color.cyan.opacity(0.38),.white.opacity(0.3)],center:.center,startRadius:1,endRadius:19))
                Image(systemName:"location.north.fill").font(.system(size:15,weight:.bold)).foregroundStyle(Color(red:0.03,green:0.18,blue:0.38)).rotationEffect(.degrees(-24))
            }.scaleEffect(0.94+sin(time*4)*0.055)
        }.frame(width:35,height:35)
    }
}
struct DragHandle:NSViewRepresentable {
    class Handle:NSView {
        override func acceptsFirstMouse(for event:NSEvent?)->Bool {true}
        override func mouseDown(with event:NSEvent) {
            let start=NSEvent.mouseLocation
            window?.performDrag(with:event)
            let delta=NSEvent.mouseLocation
            if hypot(delta.x-start.x,delta.y-start.y)<3 {click?()}
            if let panel=window as? Bar {panel.snap()}
        }
        var click:(()->Void)?
    }
    var click:()->Void
    func makeNSView(context:Context)->Handle {let v=Handle();v.click=click;return v}
    func updateNSView(_ nsView:Handle,context:Context) { nsView.click=click }
}
struct Strip:View {
    @ObservedObject var s:Session
    @State private var hover=false
    @FocusState var input:Bool
    private var title:String {
        if s.held{return "已让你接管"}
        if !s.pending.isEmpty{return "等待确认"}
        if !s.transcript.isEmpty{return s.transcript}
        if s.busy{return s.modelRunning ? "正在思考" : "正在操作"}
        return "正在聆听"
    }
    func icon(_ name:String,_ hint:String,_ action:@escaping ()->Void)->some View {
        Button(action:action){Image(systemName:name).font(.system(size:15,weight:.medium)).frame(width:24,height:26).contentShape(Rectangle())}.buttonStyle(.plain).help(hint).accessibilityLabel(hint)
    }
    func expand(){s.editing=true;s.focus?()}
    @ViewBuilder var stop:some View {
        Button{ s.stop() }label:{Image(systemName:"stop.circle.fill").font(.system(size:21)).symbolRenderingMode(.palette).foregroundStyle(Color(nsColor:.windowBackgroundColor),Color.primary)}.buttonStyle(.plain).help("停止  Esc Esc").accessibilityLabel("停止")
    }
    var body:some View {
        VStack(spacing:8){
            HStack(spacing:4) {
                if hover {
                    icon("xmark.circle.fill","收起"){s.hide?()}.foregroundStyle(.secondary)
                } else {Color.clear.frame(width:24,height:26)}
                if s.compact {
                    VStack(spacing:4) {
                        Glow(active:true).overlay(DragHandle(click:expand))
                        HStack(spacing:7){
                            Text(title).lineLimit(1).font(.system(size:13,weight:.medium)).onTapGesture{expand()}
                            if hover {icon(s.listening ? "mic.fill":"mic.slash","切换语音  ⌘D"){s.microphone()}}
                            stop
                        }.padding(.leading,12).padding(.trailing,5).frame(height:32).background(.regularMaterial,in:Capsule()).overlay(Capsule().stroke(.white.opacity(0.38),lineWidth:1))
                    }
                } else {
                    HStack(spacing:4) {
                        DragHandle(click:expand).frame(width:9)
                        TextField("控制电脑",text:$s.draft,prompt:Text("控制电脑").foregroundStyle(Color.primary.opacity(0.8))).textFieldStyle(.plain).font(.system(size:15)).focused($input)
                            .onSubmit {s.submit(s.draft)}
                            .onChange(of:s.draft){_,new in if !new.isEmpty && s.busy {s.rememberInterrupted();s.cancel()} }
                        if s.marked {icon("eraser","清除所有标注"){s.clear()}}
                        if !s.draft.trim.isEmpty {icon("arrow.up.circle.fill","执行"){s.submit(s.draft)}.foregroundStyle(Color.accentColor)}
                        icon(s.listening ? "mic.fill":"mic",s.listening ? "静音  ⌘D":"语音输入  ⌘D"){s.microphone()}.foregroundStyle(s.listening ? Color.blue:Color.primary)
                        if s.busy || s.listening {stop}
                    }
                    .padding(.leading,3).padding(.trailing,9)
                    .frame(width:s.draft.count>18 || s.listening || s.busy ? 394 : 282,height:42)
                    .background(.regularMaterial,in:Capsule()).background(Color(nsColor:.windowBackgroundColor).opacity(0.78),in:Capsule())
                    .overlay(Capsule().stroke(.white.opacity(0.56),lineWidth:1).allowsHitTesting(false))
                    .overlay(Capsule().stroke(Color.blue.opacity(input ? 0.65 : 0.24),lineWidth:1).allowsHitTesting(false))
                    .shadow(color:.blue.opacity(input ? 0.48 : 0.16),radius:7)
                    .overlay(alignment:.bottom){DragHandle(click:expand).frame(width:170,height:6)}
                }
                if hover {icon("gearshape.fill","设置  ⌘,"){s.settings?()}.foregroundStyle(.secondary)}
                else {Color.clear.frame(width:24,height:26)}
            }
            .padding(.horizontal,3).padding(.vertical,3)
            .contentShape(Rectangle()).onHover{hover=$0}
            .contextMenu{Button("设置…"){s.settings?()};Button("清除标注"){s.clear()};Button("收起"){s.hide?()};Button("退出"){NSApp.terminate(nil)}}
            if !s.pending.isEmpty {
                VStack(alignment:.leading,spacing:10){
                    Text("允许这一步？").font(.headline)
                    ScrollView{Text(s.pending).frame(maxWidth:.infinity,alignment:.leading).textSelection(.enabled)}.frame(maxHeight:58)
                    HStack {Spacer();Button("取消"){s.approve(false)};Button("允许一次"){s.approve(true)}.buttonStyle(.borderedProminent)}
                }.padding(16).frame(width:368).background(.regularMaterial,in:RoundedRectangle(cornerRadius:20))
            } else if !s.message.isEmpty {
                HStack(alignment:.top,spacing:8) {
                    ScrollView {Text(s.message).font(.system(size:14)).textSelection(.enabled).fixedSize(horizontal:false,vertical:true).frame(maxWidth:.infinity,alignment:.leading)}.frame(height:s.message.count>46 ? 84 : 40)
                    if !s.practice && (!s.canSee || !s.canAct) {Button("设置"){s.settings?()}}
                    icon("xmark","关闭"){s.message=""}
                }.padding(12).frame(width:400).background(.regularMaterial,in:RoundedRectangle(cornerRadius:17))
            }
            if s.practice {
                AlbumView(album:s.album).frame(width:482,height:168)
                HStack{Text("练习相册").bold();Text("试试「圈出收藏」，再说「点它」");Spacer();Button("返回桌面"){s.stop();s.practice=false}}.font(.system(size:12)).padding(10).frame(width:482).background(.regularMaterial,in:Capsule())
            }
        }
        .padding(.vertical,12).frame(maxWidth:.infinity,maxHeight:.infinity,alignment:.top)
        .onAppear {s.focus={s.panel?.makeKeyAndOrderFront(nil);DispatchQueue.main.async {input=true}}}
        .onChange(of:s.editing){_,v in if !v {input=false}}
        .onChange(of:s.draft){_,_ in s.resize?()}
    }
}
struct SettingsView:View {
    @ObservedObject var s:Session
    @State private var screen=false
    @State private var access=false
    @State private var audio=false
    @State private var speech=false
    @State private var installed=false
    let refresh=Timer.publish(every:1,on:.main,in:.common).autoconnect()
    func update(){
        screen=CGPreflightScreenCaptureAccess();access=AXIsProcessTrusted()
        audio=AVCaptureDevice.authorizationStatus(for:.audio) == .authorized
        speech=SFSpeechRecognizer.authorizationStatus() == .authorized
        installed=s.planner.installed
    }
    func row(_ icon:String,_ name:String,_ yes:Bool,_ request:@escaping ()->Void)->some View {
        HStack{Label(name,systemImage:icon);Spacer();if yes {Image(systemName:"checkmark.circle.fill").foregroundStyle(.green).help("已允许")} else {Button("允许…",action:request)}}
    }
    func privacy(_ name:String){NSWorkspace.shared.open(URL(string:"x-apple.systempreferences:com.apple.preference.security?Privacy_"+name)!)}
    var body:some View {
        Form {
            Section {
                Picker("唤起或收起",selection:$s.shortcut){ForEach(0..<Hotkey.names.count,id:\.self){i in Text(Hotkey.names[i]).tag(i)}}
                Picker("操作速度",selection:$s.speed){Text("慢速").tag(0);Text("平衡").tag(1);Text("快速").tag(2)}.pickerStyle(.segmented)
                Picker("模型速度",selection:$s.fast){Text("默认").tag(false);Text("最快").tag(true)}.pickerStyle(.segmented)
                Toggle("每一步都先确认",isOn:$s.review)
                TextField("自定义指令",text:$s.preference,prompt:Text("例如，用 Safari 浏览网页"),axis:.vertical).lineLimit(1...4)
            } footer:{Text("最快模式会降低分辨率和推理强度。模型提出的桌面操作、键入和敏感操作始终需要确认。")}
            Section("隐私与权限") {
                row("display","屏幕录制",screen){if !CGRequestScreenCaptureAccess(){privacy("ScreenCapture")}}
                row("cursorarrow.motionlines","辅助功能",access){_ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt":true] as CFDictionary);privacy("Accessibility")}
                row("mic","麦克风",audio){if AVCaptureDevice.authorizationStatus(for:.audio) == .denied {privacy("Microphone")} else {AVCaptureDevice.requestAccess(for:.audio){_ in}}}
                row("waveform","语音识别",speech){if SFSpeechRecognizer.authorizationStatus() == .denied {privacy("SpeechRecognition")}else{SFSpeechRecognizer.requestAuthorization{_ in}}}
            }
            Section {
                LabeledContent("Responses API",value:installed ? "已配置":"终端运行 groundrise setup")
                HStack {Button(s.practice ? "返回桌面":"打开练习相册"){s.stop();s.practice.toggle();NSApp.keyWindow?.close();s.focus?()};Spacer();Button("完成"){NSApp.keyWindow?.close();s.focus?()}.keyboardShortcut(.defaultAction)}
            } footer:{Text("⌘D 切换语音与打字，连按两次 Esc 停止。语音在本机转写。视觉任务会把屏幕和指令发给已配置的 API。")}
        }.formStyle(.grouped).frame(width:460,height:650).onAppear{update()}.onReceive(refresh){_ in update()}
    }
}
