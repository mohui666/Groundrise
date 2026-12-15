import AppKit
import SwiftUI
import Carbon.HIToolbox

@MainActor final class Bar:NSPanel {
    var position=1
    var sizing=false
    override var canBecomeKey:Bool {true}
    override var canBecomeMain:Bool {false}
    init(_ s:Session){
        super.init(contentRect:NSRect(x:0,y:0,width:362,height:76),styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        title="Groundrise";isFloatingPanel=true;level = .floating;hidesOnDeactivate=false
        backgroundColor = .clear;isOpaque=false;hasShadow=true;isReleasedWhenClosed=false
        collectionBehavior=[.canJoinAllSpaces,.fullScreenAuxiliary,.ignoresCycle]
        let host=NSHostingView(rootView:Strip(s:s))
        host.sizingOptions=[]
        contentView=host
        s.panel=self;s.marks.panel=self
        s.resize={ [weak self,weak s] in
            guard let self,!self.sizing else{return}
            self.sizing=true
            DispatchQueue.main.async{self.sizing=false;if let s {self.adjust(s)}}
        }
    }
    func adjust(_ s:Session){
        var h:CGFloat=s.compact || s.practice ? 105:72
        var w:CGFloat=s.compact ? (s.transcript.isEmpty && s.statusLine.isEmpty ? 296:460) : s.draft.count>18 || s.busy || s.listening ? 472:366
        if s.allowLiveAudio {h+=176;w=max(w,414)}
        else if !s.message.isEmpty {h+=s.message.count>46 ? 122:78;w=max(w,440)}
        if s.showRates && s.liveMode && (s.busy || s.listening){h+=32;w=max(w,344)}
        if s.practice {h+=236;w=516}
        let visible=(screen ?? NSScreen.main)?.visibleFrame ?? .zero
        let x=position==0 ? visible.minX+5 : position==2 ? visible.maxX-w-5 : visible.midX-w/2
        setFrame(CGRect(x:x.rounded(),y:visible.maxY-h,width:w,height:h),display:true)
    }
    func snap(){
        guard let screen else{return}
        let r=screen.visibleFrame
        let fraction=(frame.midX-r.minX)/r.width
        position=fraction<0.32 ? 0 : fraction>0.68 ? 2 : 1
        let x=position==0 ? r.minX+5 : position==2 ? r.maxX-frame.width-5 : r.midX-frame.width/2
        setFrameOrigin(CGPoint(x:x,y:r.maxY-frame.height))
    }
}

final class Hotkey {
    static let names=["⌃ 空格","⌃⌥ 空格","⌥⇧ 空格","⌃⇧ G","⌘⇧ G","⌃⌥ G","⌃⌥ S","⌘⇧ S"]
    private var ref:EventHotKeyRef?
    var invoke:(()->Void)?
    init(){
        var spec=EventTypeSpec(eventClass:OSType(kEventClassKeyboard),eventKind:UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(),{_,event,ctx in
            guard let ctx,let event else{return OSStatus(eventNotHandledErr)}
            var key=EventHotKeyID()
            GetEventParameter(event,EventParamName(kEventParamDirectObject),EventParamType(typeEventHotKeyID),nil,MemoryLayout<EventHotKeyID>.size,nil,&key)
            guard key.signature==0x47525345 else {return OSStatus(eventNotHandledErr)}
            Unmanaged<Hotkey>.fromOpaque(ctx).takeUnretainedValue().invoke?()
            return noErr
        },1,&spec,Unmanaged.passUnretained(self).toOpaque(),nil)
    }
    func bind(_ n:Int)->Bool {
        if let ref {UnregisterEventHotKey(ref);self.ref=nil}
        let codes=[kVK_Space,kVK_Space,kVK_Space,kVK_ANSI_G,kVK_ANSI_G,kVK_ANSI_G,kVK_ANSI_S,kVK_ANSI_S]
        let masks=[controlKey,controlKey|optionKey,optionKey|shiftKey,controlKey|shiftKey,cmdKey|shiftKey,controlKey|optionKey,controlKey|optionKey,cmdKey|shiftKey]
        guard codes.indices.contains(n) else{return false}
        return RegisterEventHotKey(UInt32(codes[n]),UInt32(masks[n]),EventHotKeyID(signature:0x47525345,id:1),GetApplicationEventTarget(),0,&ref)==noErr
    }
}

@main @MainActor final class Main:NSObject,NSApplicationDelegate {
    let s=Session()
    var panel:Bar!
    var preferences:NSWindow?
    var key:Hotkey!
    var global:Any?,local:Any?
    var escape=Date.distantPast
    var prev:NSRunningApplication?
    var hoverTimer:Timer?
    static func main(){
        let args=Array(CommandLine.arguments.dropFirst())
        if args.first=="practice" {
            let id="io.mohui666.Groundrise"
            if NSRunningApplication.runningApplications(withBundleIdentifier:id).contains(where:{$0.processIdentifier != getpid()}) {
                DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("io.mohui666.Groundrise.practice"),object:nil,userInfo:nil,deliverImmediately:true)
            }else{
                let options=NSWorkspace.OpenConfiguration()
                options.arguments=["--practice"]
                NSWorkspace.shared.openApplication(at:Bundle.main.bundleURL,configuration:options){_,err in exit(err==nil ? 0:1)}
                dispatchMain()
            }
            exit(0)
        }
        if args==["status"] || args==["test"] {
            let app=NSApplication.shared
            app.setActivationPolicy(.prohibited)
            Task { @MainActor in
                do{
                    let profile=try await Gateway.shared.connection()
                    print(profile.endpoint.absoluteString+" · "+profile.model)
                    if args==["test"] {
                        let screen=Realtime()
                        let speech=SpeechStream()
                        defer{screen.close();speech.stop()}
                        try await screen.start(profile,instructions:"",fast:false)
                        print("Realtime 已连接")
                        try await speech.start(profile)
                        print("实时听写已连接 · "+Connection.transcriptionModel)
                    }
                    Gateway.shared.reset()
                    exit(0)
                }catch{
                    Gateway.shared.reset()
                    FileHandle.standardError.write(Data((error.localizedDescription+"\n").utf8))
                    exit(1)
                }
            }
            app.run()
            return
        }
        if let first=args.first,["setup","login","connect","logout","help","--help"].contains(first){
            let child=Process();child.executableURL=Gateway.helper;child.arguments=args
            do {try child.run();child.waitUntilExit();exit(child.terminationStatus)}catch {exit(1)}
        }
        let app=NSApplication.shared
        let delegate=Main()
        app.delegate=delegate
        app.setActivationPolicy(.regular)
        withExtendedLifetime(delegate){app.run()}
    }
    func applicationWillFinishLaunching(_ notification:Notification){
        prev=Desktop.front
    }
    func applicationDidFinishLaunching(_ notification:Notification){
        let args=CommandLine.arguments
        panel=Bar(s)
        s.hide={ [weak self] in self?.dismiss() }
        s.settings={ [weak self] in self?.showSettings() }
        s.practice=args.contains("--practice") || args.contains("--self-test")
        menu()
        panel.adjust(s);if !args.contains("--self-test"){panel.orderFrontRegardless()}
        if args.contains("--self-test"){
            Task {await selfTest(s)}
            return
        }
        DistributedNotificationCenter.default().addObserver(self,selector:#selector(updated),name:NSNotification.Name("io.mohui666.Groundrise.updated"),object:nil)
        DistributedNotificationCenter.default().addObserver(self,selector:#selector(openPractice),name:NSNotification.Name("io.mohui666.Groundrise.practice"),object:nil)
        DistributedNotificationCenter.default().addObserver(self,selector:#selector(loggedOut),name:NSNotification.Name("io.mohui666.Groundrise.logout"),object:nil)
        key=Hotkey()
        key.invoke={ [weak self] in self?.toggle() }
        s.bindKey={ [weak self] in
            guard let self else{return}
            if !self.key.bind(self.s.shortcut){self.s.message="快捷键已被占用，请在设置里换一个。"} else {self.s.message=""}
        }
        s.bindKey?()
        let mask:NSEvent.EventTypeMask=[.keyDown,.leftMouseDown,.leftMouseDragged,.rightMouseDown,.scrollWheel]
        global=NSEvent.addGlobalMonitorForEvents(matching:mask){[weak self] e in self?.event(e)}
        local=NSEvent.addLocalMonitorForEvents(matching:mask){[weak self] e in
            guard let self else{return e}
            if e.type == .keyDown && e.window==self.panel && e.modifierFlags.contains(.command){
                if e.keyCode==2 {self.s.microphone();return nil}
                if e.keyCode==43 {self.showSettings();return nil}
                if e.keyCode==13 {self.dismiss();return nil}
            }
            if e.type == .keyDown && e.keyCode==53 {self.event(e)}
            return e
        }
        hoverTimer=Timer.scheduledTimer(withTimeInterval:0.09,repeats:true){[weak self] _ in MainActor.assumeIsolated{self?.s.marks.checkHover()}}
        DispatchQueue.main.async { self.show() }
    }
    func event(_ e:NSEvent){
        guard panel.isVisible,e.cgEvent?.getIntegerValueField(.eventSourceUserData) != Desktop.tag else{return}
        if e.type == .keyDown && e.keyCode==53 && !e.isARepeat {
            if Date().timeIntervalSince(escape)<1 {s.stop();escape = .distantPast} else {escape=Date()}
        } else if e.type == .keyDown && e.keyCode==2 && e.modifierFlags.contains(.command) && s.listening {
            s.microphone()
        } else if e.type != .mouseMoved {s.takeover()}
    }
    func show(){
        if NSApp.isActive {
            if let prev,prev.processIdentifier != getpid(),!prev.isTerminated {prev.activate(options:[])}
            else {NSApp.deactivate()}
        }
        panel.orderFrontRegardless()
        panel.makeKey()
        s.focus?()
    }
    @objc func updated(){s.stop();Gateway.shared.reset();s.message="API 配置已更新。"}
    @objc func loggedOut(){s.stop();Gateway.shared.reset();s.message="API 已断开。"}
    @objc func toggle(){if panel.isVisible {dismiss()} else {show()}}
    func dismiss(){s.stop();panel.orderOut(nil)}
    @objc func showSettings(){
        if Desktop.front?.processIdentifier != getpid(){prev=Desktop.front}
        s.stop()
        if preferences==nil {
            let w=NSWindow(contentRect:CGRect(x:0,y:0,width:480,height:min(744,(NSScreen.main?.visibleFrame.height ?? 810)-60)),styleMask:[.titled,.closable],backing:.buffered,defer:false)
            w.title="Groundrise 设置";w.isReleasedWhenClosed=false
            w.contentView=NSHostingView(rootView:SettingsView(s:s))
            w.center()
            preferences=w
            NotificationCenter.default.addObserver(self,selector:#selector(back),name:NSWindow.willCloseNotification,object:w)
        }
        panel.orderOut(nil)
        NSApp.activate(ignoringOtherApps:true);preferences?.makeKeyAndOrderFront(nil)
    }
    @objc func back(){ DispatchQueue.main.async{self.show()} }
    @objc func openPractice(){
        s.stop();s.practice=true;show()
    }
    @objc func practice(){s.stop();s.practice.toggle();show()}
    @objc func quit(){NSApp.terminate(nil)}
    @objc func stop(){s.stop()}
    @objc func mic(){s.microphone()}
    @objc func feedback(){
        let panel=NSSavePanel()
        panel.nameFieldStringValue="Groundrise-feedback.txt"
        let field=NSTextField(frame:CGRect(x:0,y:0,width:330,height:56))
        field.placeholderString="你遇到了什么问题？"
        panel.accessoryView=field
        panel.prompt="保存反馈"
        if panel.runModal() == .OK,let url=panel.url {try? field.stringValue.write(to:url,atomically:true,encoding:.utf8)}
    }
    func applicationDockMenu(_ sender:NSApplication)->NSMenu?{
        let menu=NSMenu()
        for (title,sel) in [("显示或收起",#selector(toggle)),("停止",#selector(stop)),("设置…",#selector(showSettings)),("记录反馈…",#selector(feedback))] {menu.addItem(withTitle:title,action:sel,keyEquivalent:"").target=self}
        return menu
    }
    func menu(){
        let root=NSMenu(),app=NSMenu(),edit=NSMenu(title:"编辑")
        let m=root.addItem(withTitle:"Groundrise",action:nil,keyEquivalent:"");m.submenu=app
        for (title,sel,k) in [("设置…",#selector(showSettings),","),("语音与打字",#selector(mic),"d"),("练习相册",#selector(practice),""),("停止",#selector(stop),""),("收起",#selector(toggle),"w"),("退出 Groundrise",#selector(quit),"q")] {app.addItem(withTitle:title,action:sel,keyEquivalent:k).target=self}
        root.addItem(withTitle:"编辑",action:nil,keyEquivalent:"").submenu=edit
        for (name,action,k) in [("撤销","undo:","z"),("剪切","cut:","x"),("复制","copy:","c"),("粘贴","paste:","v"),("全选","selectAll:","a")] {edit.addItem(withTitle:name,action:Selector(action),keyEquivalent:k)}
        NSApp.mainMenu=root
    }
    func applicationShouldHandleReopen(_ sender:NSApplication,hasVisibleWindows flag:Bool)->Bool {if preferences?.isVisible != true {show()};return true}
    func applicationWillTerminate(_ notification:Notification){s.stop();Gateway.shared.reset()}
}
