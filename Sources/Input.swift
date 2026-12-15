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
    static var onRoute:((String)->Void)?
    static func focusedElement(_ binding:WindowBinding?=nil) -> AXUIElement? {
        var obj:CFTypeRef?
        let root=binding.map{AXUIElementCreateApplication($0.pid)} ?? AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(root,0.12)
        guard AXUIElementCopyAttributeValue(root,kAXFocusedUIElementAttribute as CFString,&obj) == .success,let obj,CFGetTypeID(obj)==AXUIElementGetTypeID() else {return nil}
        return (obj as! AXUIElement)
    }
    static func element(at point:CGPoint)->AXUIElement? {
        let root=AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(root,0.08)
        var target:AXUIElement?
        if AXUIElementCopyElementAtPosition(root,Float(point.x),Float(point.y),&target) != .success{return nil}
        return target
    }
    static func verifyField(_ previous:AXUIElement?,binding:WindowBinding?=nil,shortcut:Bool=false) throws {
        if shortcut && previous==nil && focusedElement(binding)==nil{return}
        guard let previous,let field=focusedElement(binding),CFEqual(previous,field) else{throw Failure("输入焦点不明确或已改变。请重新选中输入框。")}
        try PrivateInput.check(field)
    }
    static func execute(_ step:Step,_ p:CGPoint?,_ end:CGPoint?,speed:Int,pid:pid_t,binding:WindowBinding?=nil,systemPointer:Bool=false,halo:((CGPoint,Bool)->Void)?=nil,interrupted:()->Bool) async throws {
        func check() throws {
            try Task.checkCancellation()
            if interrupted(){throw Failure("你已接管键鼠，操作已中止。")}
            if let binding{
                try binding.requireAvailable(key:step.action == .type || step.action == .key)
                if systemPointer && front?.processIdentifier != pid {throw Failure("请先将目标窗口切回前台。")}
            }
            guard AXIsProcessTrusted(),(binding?.pid ?? front?.processIdentifier)==pid,pid != getpid() else {throw Failure("前台应用或辅助功能权限已改变。")}
        }
        try check()
        try PrivateInput.check(focusedElement(binding))
        let source=CGEventSource(stateID:.privateState)
        func key(_ e:CGEvent?)throws{guard let e else{throw Failure("无法创建按键事件。")};e.setIntegerValueField(.eventSourceUserData,value:tag);e.postToPid(pid)}
        if systemPointer,let p,[.click,.move,.right,.double,.drag,.scroll].contains(step.action) {
            // Direct events go through WindowServer only when the user chose
            // the system pointer. Keep the independent path as the default.
            if let binding {
                guard binding.inFront,binding.bounds.contains(p),end.map(binding.bounds.contains) ?? true,
                      WindowBinding.visible().first(where:{$0.bounds.contains(p)})?.id==binding.id else{
                    throw Failure("请把目标窗口切回前台。")
                }
            }
            try PrivateInput.check(element(at:p))
            onRoute?("system."+step.action.rawValue)
            try await SystemPointer.perform(step,at:p,end:end,speed:speed,halo:halo,check:check)
            return
        }
        switch step.action {
        case .scroll:
            let d=step.text
            guard ["up","down","left","right"].contains(d) else {throw Failure("未知滚动方向。")}
            guard let p else{throw Failure("请指定滚动区域。")}
            let dest=try AssistiveInput.target(pid:pid,at:p,binding:binding)
            if try AssistiveInput.scroll(dest,direction:d) {onRoute?("AXScroll");return}
            guard dest.window != 0 else{throw Failure("无法在此区域独立滚动。")}
            onRoute?("direct.scroll")
            for amount:Int32 in [100,150,130,80]{
                try check()
                try dest.wheel(at:p,dx:d=="left" ? amount:d=="right" ? -amount:0,dy:d=="up" ? amount:d=="down" ? -amount:0)
                try await Task.sleep(for:.milliseconds([36,17,9][speed]))
            }
        case .type:
            guard step.text.count<=4000 else {throw Failure("一次最多输入 4000 个字符。")}
            let field=focusedElement(binding)
            var index=step.text.startIndex
            while index != step.text.endIndex {
                try check();try verifyField(field,binding:binding)
                let next=step.text.index(index,offsetBy:[1,4,10][speed],limitedBy:step.text.endIndex) ?? step.text.endIndex
                let fragment=String(step.text[index..<next]);index=next
                // A successful AXSelectedText write can update only the visible
                // string. Deliver real edit events so the host updates its model.
                let chars=Array(fragment.utf16)
                onRoute?("direct.text")
                for down in [true,false] {
                    let e=CGEvent(keyboardEventSource:source,virtualKey:0,keyDown:down)
                    // CGEvent inherits the previous synthetic chord's flags.
                    // Literal Unicode must never become a shortcut.
                    e?.flags=[]
                    e?.keyboardSetUnicodeString(stringLength:chars.count,unicodeString:chars);try key(e)
                }
                try await Task.sleep(for:.milliseconds([52,14,5][speed]))
            }
        case .key:
            let (code,flags)=try Keyboard.parse(step.text)
            for down in [true,false] {
                let e=CGEvent(keyboardEventSource:source,virtualKey:code,keyDown:down)
                e?.flags=flags;try key(e)
            }
        case .move:return
        case .click,.right,.double,.drag:
            guard var point=p else { throw Failure("没有操作目标。") }
            let dest=try AssistiveInput.target(pid:pid,at:point,binding:binding)
            try PrivateInput.check(dest.element)
            if try AssistiveInput.press(dest,kind:step.action){onRoute?("AX."+step.action.rawValue);return}
            guard dest.window != 0 else {throw Failure("该控件不支持独立操作。")}
            if let end,!dest.frame.contains(end){throw Failure("跨窗口拖放需要手动完成，已保留你的鼠标位置。")}
            onRoute?("direct."+step.action.rawValue)
            let right=step.action == .right
            func mouse(_ type:NSEvent.EventType,_ count:Int=1) throws{
                try dest.post(dest.event(type,at:point,count:count))
            }
            if step.action == .drag {
                guard let end else {throw Failure("缺少拖动终点。")}
                let start=point
                try mouse(.leftMouseDown)
                defer {try? mouse(.leftMouseUp)}
                for i in 1...32 {
                    try await Task.sleep(for:.milliseconds([35,18,9][speed]))
                    try check()
                    point=CGPoint(x:start.x+(end.x-start.x)*CGFloat(i)/32,y:start.y+(end.y-start.y)*CGFloat(i)/32)
                    try mouse(.leftMouseDragged)
                }
            } else {
                for n in 1...(step.action == .double ? 2 : 1) {
                    if n>1 {try await Task.sleep(for:.milliseconds(75));try check()}
                    try mouse(right ? .rightMouseDown : .leftMouseDown,n)
                    try mouse(right ? .rightMouseUp : .leftMouseUp,n)
                }
            }
        default:throw Failure("无法执行该操作。")
        }
    }
}

@MainActor enum SystemPointer {
    static func perform(_ step:Step,at target:CGPoint,end:CGPoint?,speed:Int,halo:((CGPoint,Bool)->Void)?,check:()throws->Void) async throws {
        let source=CGEventSource(stateID:.privateState)
        let right=step.action == .right
        func post(_ event:CGEvent?,count:Int=0)throws {
            guard let event else{throw Failure("无法创建鼠标事件。")}
            event.flags=[]
            event.setIntegerValueField(.eventSourceUserData,value:Desktop.tag)
            if count>0 {event.setIntegerValueField(.mouseEventClickState,value:Int64(count))}
            event.post(tap:.cghidEventTap)
        }
        func send(_ type:CGEventType,_ point:CGPoint,_ count:Int=0)throws {
            halo?(point,type == .leftMouseDown || type == .leftMouseDragged || type == .rightMouseDown)
            try post(CGEvent(mouseEventSource:source,mouseType:type,mouseCursorPosition:point,mouseButton:right ? .right:.left),count:count)
        }
        func glide(from start:CGPoint,to finish:CGPoint,drag:Bool=false)async throws {
            let frames=drag ? [34,23,13][speed]:[25,14,6][speed]
            for i in 1...frames {
                try check()
                let t=CGFloat(i)/CGFloat(frames),u=t*t*(3-2*t)
                let p=CGPoint(x:start.x+(finish.x-start.x)*u,y:start.y+(finish.y-start.y)*u)
                try send(drag ? .leftMouseDragged:.mouseMoved,p)
                try await Task.sleep(for:.milliseconds(12))
            }
        }
        try await glide(from:CGEvent(source:nil)?.location ?? target,to:target)
        try check()
        switch step.action {
        case .move:return
        case .scroll:
            let d=step.text
            guard ["up","down","left","right"].contains(d) else{throw Failure("未知滚动方向。")}
            for value:Int32 in [74,123,132,88,43]{
                try check()
                let wheel=CGEvent(scrollWheelEvent2Source:source,units:.pixel,wheelCount:2,
                                 wheel1:d=="up" ? value:d=="down" ? -value:0,
                                 wheel2:d=="left" ? value:d=="right" ? -value:0,wheel3:0)
                wheel?.location=target
                try post(wheel)
                try await Task.sleep(for:.milliseconds([35,17,9][speed]))
            }
        case .drag:
            guard let end else{throw Failure("缺少拖动终点。")}
            try send(.leftMouseDown,target,1)
            defer{try? send(.leftMouseUp,CGEvent(source:nil)?.location ?? target,1)}
            try await glide(from:target,to:end,drag:true)
        default:
            for index in 1...(step.action == .double ? 2:1){
                if index>1{try await Task.sleep(for:.milliseconds(66))}
                try check()
                try send(right ? .rightMouseDown:.leftMouseDown,target,index)
                defer{try? send(right ? .rightMouseUp:.leftMouseUp,target,index)}
                try await Task.sleep(for:.milliseconds(38))
            }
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
        do {try tapMicrophone(node,format){buf,_ in req.append(buf)}}catch{request=nil;fail(error.localizedDescription);return}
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
