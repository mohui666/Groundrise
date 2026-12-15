import AppKit
import Speech
import AVFoundation
import Carbon.HIToolbox

enum Keyboard {
    static let codes:[String:CGKeyCode]=["a":0,"s":1,"d":2,"f":3,"h":4,"g":5,"z":6,"x":7,"c":8,"v":9,"b":11,"q":12,"w":13,"e":14,"r":15,"y":16,"t":17,"1":18,"2":19,"3":20,"4":21,"6":22,"5":23,"=":24,"9":25,"7":26,"-":27,"8":28,"0":29,"]":30,"o":31,"u":32,"[":33,"i":34,"p":35,"enter":36,"l":37,"j":38,"'":39,"k":40,";":41,",":43,"/":44,"n":45,"m":46,".":47,"tab":48,"space":49,"delete":51,"esc":53,"left":123,"right":124,"down":125,"up":126,"回车":36,"换行":36,"空格":49,"删除":51,"方向左":123,"方向右":124,"方向下":125,"方向上":126]
    static func parse(_ raw:String)throws->(CGKeyCode,CGEventFlags){
        var str=raw.token
        for (a,b) in [("⌘","cmd+"),("⇧","shift+"),("⌥","opt+"),("⌃","ctrl+"),("加","+"),("回车键","enter"),("return","enter"),("全选","cmd+a"),("复制","cmd+c"),("粘贴","cmd+v"),("撤销","cmd+z"),("保存","cmd+s")] {str=str.replacingOccurrences(of:a,with:b)}
        var keys=str.split(separator:"+").map(String.init)
        guard let last=keys.popLast(),let code=codes[last] else {throw Failure("不支持该按键，试试 ⌘F 或回车。")}
        var flags:CGEventFlags=[]
        for k in keys {switch k {
        case "command","cmd":flags.insert(.maskCommand)
        case "shift":flags.insert(.maskShift)
        case "ctrl","control":flags.insert(.maskControl)
        case "option","opt","alt":flags.insert(.maskAlternate)
        default:throw Failure("无法识别组合键。")
        }}
        return (code,flags)
    }
}
@MainActor enum Desktop {
    static let tag:Int64=0x47525345
    static var front:NSRunningApplication? {NSWorkspace.shared.frontmostApplication}
    static func app(_ title:String)throws-> URL {
        let ids=["备忘录":"com.apple.Notes","文本编辑":"com.apple.TextEdit","访达":"com.apple.finder","系统设置":"com.apple.systempreferences","计算器":"com.apple.calculator","浏览器":"com.apple.Safari","日历":"com.apple.iCal","预览":"com.apple.Preview","邮件":"com.apple.mail","信息":"com.apple.MobileSMS","音乐":"com.apple.Music","照片":"com.apple.Photos","地图":"com.apple.Maps","谷歌浏览器":"com.google.Chrome"]
        if let id=ids[title],let url=NSWorkspace.shared.urlForApplication(withBundleIdentifier:id){return url}
        if let active=NSWorkspace.shared.runningApplications.first(where:{$0.localizedName?.token==title.token}),let url=active.bundleURL {return url}
        for root in ["/Applications","/System/Applications","/System/Applications/Utilities",NSHomeDirectory()+"/Applications"] {
            let urls=(try? FileManager.default.contentsOfDirectory(at:URL(fileURLWithPath:root),includingPropertiesForKeys:nil)) ?? []
            if let u=urls.first(where:{$0.pathExtension=="app" && $0.deletingPathExtension().lastPathComponent.token==title.token}) {return u}
        }
        throw Failure("没有找到应用「\(title)」。请使用应用全名。")
    }
    static func open(_ url:URL) async throws {
        let cfg=NSWorkspace.OpenConfiguration()
        cfg.activates=true
        let app=try await NSWorkspace.shared.openApplication(at:url,configuration:cfg)
        for _ in 0..<30 {
            try Task.checkCancellation()
            if front?.processIdentifier==app.processIdentifier{return}
            try await Task.sleep(for:.milliseconds(100))
        }
        throw Failure("应用尚未切到前台，已暂停。")
    }
    static func post(_ e:CGEvent?) {
        e?.setIntegerValueField(.eventSourceUserData,value:tag)
        e?.post(tap:.cghidEventTap)
    }
    static func focusedElement() -> AXUIElement? {
        var obj:CFTypeRef?
        guard AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(),kAXFocusedUIElementAttribute as CFString,&obj) == .success,let obj,CFGetTypeID(obj)==AXUIElementGetTypeID() else {return nil}
        return (obj as! AXUIElement)
    }
    static func verifyField(_ previous:AXUIElement?) throws {
        guard let previous,let field=focusedElement(),CFEqual(previous,field) else{throw Failure("输入焦点不明确或已改变。请重新选中输入框。")}
        var value:CFTypeRef?
        AXUIElementCopyAttributeValue(field,kAXSubroleAttribute as CFString,&value)
        if (value as? String)==(kAXSecureTextFieldSubrole as String) {throw Failure("密码栏请手动输入。")}
    }
    static func execute(_ step:Step,_ p:CGPoint?,_ end:CGPoint?,speed:Int,pid:pid_t,interrupted:()->Bool) async throws {
        func check() throws {
            try Task.checkCancellation()
            if interrupted(){throw Failure("你已接管键鼠，操作已中止。")}
            guard AXIsProcessTrusted(),front?.processIdentifier==pid,pid != getpid() else {throw Failure("前台应用或辅助功能权限已改变。")}
        }
        try check()
        switch step.action {
        case .scroll:
            let d=step.text
            guard ["up","down","left","right"].contains(d) else {throw Failure("未知滚动方向。")}
            if let p {post(CGEvent(mouseEventSource:nil,mouseType:.mouseMoved,mouseCursorPosition:p,mouseButton:.left))}
            post(CGEvent(scrollWheelEvent2Source:nil,units:.pixel,wheelCount:2,wheel1:d=="up" ? 460 : d=="down" ? -460 : 0,wheel2:d=="left" ? 460 : d=="right" ? -460 : 0,wheel3:0))
        case .type:
            guard step.text.count<=4000 else {throw Failure("一次最多输入 4000 个字符。")}
            let field=focusedElement()
            for ch in step.text {
                try check();try verifyField(field)
                let chars=Array(String(ch).utf16)
                for down in [true,false] {
                    let e=CGEvent(keyboardEventSource:nil,virtualKey:0,keyDown:down)
                    e?.keyboardSetUnicodeString(stringLength:chars.count,unicodeString:chars);post(e)
                }
                try await Task.sleep(for:.milliseconds([63,20,4][speed]))
            }
        case .key:
            let (code,flags)=try Keyboard.parse(step.text)
            for down in [true,false] {
                let e=CGEvent(keyboardEventSource:nil,virtualKey:code,keyDown:down)
                e?.flags=flags;post(e)
            }
        case .move,.click,.right,.double,.drag:
            guard var point=p else { throw Failure("没有操作目标。") }
            let right=step.action == .right
            func mouse(_ type:CGEventType,_ count:Int64=1) {
                let e=CGEvent(mouseEventSource:nil,mouseType:type,mouseCursorPosition:point,mouseButton:right ? .right : .left)
                e?.setIntegerValueField(.mouseEventClickState,value:count);post(e)
            }
            mouse(.mouseMoved)
            if step.action == .move {return}
            if step.action == .drag {
                guard let end else {throw Failure("缺少拖动终点。")}
                let start=point
                mouse(.leftMouseDown)
                defer {mouse(.leftMouseUp)}
                for i in 1...32 {
                    try await Task.sleep(for:.milliseconds([35,18,9][speed]))
                    try check()
                    point=CGPoint(x:start.x+(end.x-start.x)*CGFloat(i)/32,y:start.y+(end.y-start.y)*CGFloat(i)/32)
                    mouse(.leftMouseDragged)
                }
            } else {
                for n in 1...(step.action == .double ? 2 : 1) {
                    if n>1 {try await Task.sleep(for:.milliseconds(75));try check()}
                    mouse(right ? .rightMouseDown : .leftMouseDown,Int64(n))
                    mouse(right ? .rightMouseUp : .leftMouseUp,Int64(n))
                }
            }
        default:throw Failure("无法执行该操作。")
        }
    }
}

final class Voice {
    private var engine=AVAudioEngine()
    private var job:SFSpeechRecognitionTask?
    private var request:SFSpeechAudioBufferRecognitionRequest?
    private var timer:Timer?
    private var epoch=0
    var active=false
    var partial:((String)->Void)?
    var commit:((String)->Void)?
    var failed:((String)->Void)?
    func stop(){
        epoch+=1;active=false;timer?.invalidate()
        if request != nil {engine.stop();engine.inputNode.removeTap(onBus:0)}
        request?.endAudio();request=nil;job?.cancel();job=nil
    }
    func start(){
        stop();active=true
        let id=epoch
        AVCaptureDevice.requestAccess(for:.audio){ok in
            DispatchQueue.main.async {
                guard id==self.epoch else{return}
                guard ok else {self.fail("请在隐私与安全性中开启麦克风。");return}
                SFSpeechRecognizer.requestAuthorization {status in
                    DispatchQueue.main.async {
                        guard id==self.epoch else{return}
                        guard status == .authorized else {self.fail("请允许语音识别。");return}
                        self.listen()
                    }
                }
            }
        }
    }
    private func fail(_ msg:String){stop();failed?(msg)}
    private func listen(){
        guard let rec=SFSpeechRecognizer(locale:Locale(identifier:"zh-CN")),rec.supportsOnDeviceRecognition,rec.isAvailable else {fail("设备上的中文语音识别暂不可用。");return}
        let id=epoch
        engine=AVAudioEngine()
        let node=engine.inputNode,format=node.outputFormat(forBus:0)
        guard format.channelCount>0,format.sampleRate>0 else{fail("未检测到可用的麦克风。");return}
        let req=SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults=true;req.requiresOnDeviceRecognition=true;req.taskHint = .dictation
        request=req
        node.installTap(onBus:0,bufferSize:1024,format:format){buf,_ in req.append(buf)}
        do {try engine.start()}catch{fail(error.localizedDescription);return}
        job=rec.recognitionTask(with:req){result,error in
            DispatchQueue.main.async {
                guard self.epoch==id else{return}
                if let result {
                    let s=result.bestTranscription.formattedString.trim
                    guard !s.isEmpty else{return}
                    self.partial?(s)
                    guard self.epoch==id else{return}
                    self.timer?.invalidate()
                    self.timer=Timer.scheduledTimer(withTimeInterval:result.isFinal ? 0.01 : 0.8,repeats:false){_ in
                        guard self.epoch==id else{return}
                        self.stop();self.active=true;self.commit?(s)
                        if self.active {self.listen()}
                    }
                } else if let error {
                    if (error as NSError).code==1110 {self.stop();self.active=true;self.listen()}
                    else {self.fail(error.localizedDescription)}
                }
            }
        }
    }
}
