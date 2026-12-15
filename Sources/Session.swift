import SwiftUI
import AppKit

@MainActor final class Session:ObservableObject {
    @Published var draft=""
    @Published var message="" {didSet{resize?()}}
    @Published var busy=false {didSet{resize?()}}
    @Published var listening=false {didSet{resize?()}}
    @Published var transcript=""
    @Published var practice=false {didSet{resize?()}}
    @Published var pending="" {didSet{resize?()}}
    @Published var editing=true {didSet{resize?()}}
    @Published var marked=false
    @Published var held=false
    @Published var speed=UserDefaults.standard.object(forKey:"speed") as? Int ?? 1 {didSet{UserDefaults.standard.set(speed,forKey:"speed")}}
    @Published var fast=UserDefaults.standard.bool(forKey:"fast") {didSet{UserDefaults.standard.set(fast,forKey:"fast")}}
    @Published var review=UserDefaults.standard.bool(forKey:"review") {didSet{UserDefaults.standard.set(review,forKey:"review")}}
    @Published var preference=UserDefaults.standard.string(forKey:"preference") ?? "" {didSet{UserDefaults.standard.set(preference,forKey:"preference")}}
    @Published var shortcut=UserDefaults.standard.integer(forKey:"shortcut") {didSet{UserDefaults.standard.set(shortcut,forKey:"shortcut");bindKey?()}}
    var resize:(()->Void)?,hide:(()->Void)?,settings:(()->Void)?,bindKey:(()->Void)?,focus:(()->Void)?
    weak var panel:NSPanel?
    let voice=Voice(),capture=Capture(),marks=Marks(),album=Album(),planner=Planner()
    private var history=[String]()
    private var previous=""
    private var worker:Task<Void,Never>?
    private var serial=0
    private var answer:CheckedContinuation<Bool,Never>?
    private var lastInput=Date.distantPast
    private var prefix=""
    private var early:Task<Void,Never>?
    private var expiration:Task<Void,Never>?
    var compact:Bool { !editing && (busy || listening) }
    var canSee:Bool {practice || CGPreflightScreenCaptureAccess()}
    var canAct:Bool {practice || AXIsProcessTrusted()}
    @Published var modelRunning=false
    var failure:String?
    private var actionsTaken=[String]()
    private var userTurn=""
    private var lastReference:(Frame,Hit)?
    var interruptionContext=""
    func forgetReference(){previous="";lastReference=nil}
    func labels(_ f:Frame)async throws->[Hit]{
        var labels=try await f.recognize()
        if practice {
            let names=["上一张","下一张",album.favorite ? "取消收藏":"收藏"]
            for (i,rect) in album.buttons.enumerated() {
                let b=rect.offsetBy(dx:f.area.minX,dy:f.area.minY)
                if !labels.contains(where:{$0.label.token==names[i].token && b.contains($0.rect.center)}) {
                    labels.append(Hit(label:names[i],rect:b.insetBy(dx:10,dy:4)))
                }
            }
        }
        return labels
    }
    init(){
        voice.failed={ [weak self] s in self?.listening=false;self?.message=s;self?.editing=true }
        voice.partial={ [weak self] s in self?.hear(s) }
        voice.commit={ [weak self] s in self?.heard(s) }
        album.changed={ [weak self] in self?.clear() }
    }
    func microphone(){
        if listening {mute();editing=true;focus?();return}
        listening=true;editing=false;message="";transcript="";voice.start()
    }
    func mute(){early?.cancel();prefix="";voice.stop();listening=false;transcript=""}
    func hear(_ s:String){
        if transcript.isEmpty && busy {rememberInterrupted();cancel()}
        transcript=s
        if ["停止","停一下","停下","取消","别动"].contains(s.clean) {stop();return}
        guard prefix.isEmpty else{return}
        early?.cancel()
        let delim=["然后","接着","再"].compactMap{s.splitOnce($0)?.0}.first
        guard let first=delim,let steps=Commands.parse(first),steps.count==1,[.circle,.box,.arrow,.open,.read].contains(steps[0].action) else{return}
        early=Task{
            try? await Task.sleep(for:.milliseconds(180))
            guard !Task.isCancelled,self.listening,self.prefix.isEmpty else{return}
            self.prefix=first;self.submit(first,spoken:true)
        }
    }
    func heard(_ s:String){
        early?.cancel();transcript=""
        let part=prefix;prefix=""
        if !part.isEmpty,s.hasPrefix(part) {
            let rest=String(s.dropFirst(part.count)).clean
            let command=["然后","接着","再"].first(where:rest.hasPrefix).map {String(rest.dropFirst($0.count))} ?? rest
            if !command.isEmpty {
                let active=worker,version=serial
                Task{await active?.value;if version==serial && failure==nil && listening && transcript.isEmpty {submit(command,spoken:true)}}
            }
        } else {submit(s,spoken:true)}
    }
    func clear(){marks.clear();marked=false}
    func cancel(){
        serial+=1;worker?.cancel();worker=nil;expiration?.cancel()
        answer?.resume(returning:false);answer=nil;pending=""
        capture.stop();marks.hidePointer();busy=false;held=false;modelRunning=false;lastInput = .distantPast
    }
    func stop(){
        cancel();mute();clear();editing=true;message="";forgetReference();history=[];actionsTaken=[];userTurn="";interruptionContext=""
    }
    func takeover(){
        guard busy,pending.isEmpty,!practice else{return}
        lastInput=Date();held=true
    }
    func yieldForInput() async throws {
        while Date().timeIntervalSince(lastInput)<1.15 {try await Task.sleep(for:.milliseconds(80))}
        try Task.checkCancellation();held=false
    }
    func approve(_ ok:Bool) {let cont=answer;answer=nil;pending="";cont?.resume(returning:ok)}
    func confirm(_ desc:String) async throws {
        try Task.checkCancellation()
        pending=desc
        let ok=await withCheckedContinuation{answer=$0}
        guard ok else{throw Failure("操作已取消。")}
        try Task.checkCancellation()
    }
    func frame() async throws -> Frame {
        if practice{return try album.capture()}
        return try await capture.frame()
    }
    func rememberInterrupted(){
        interruptionContext="上一条要求："+userTurn+"，已执行："+actionsTaken.joined(separator:"、")+"。用户随后打断了任务。"
    }
    func submit(_ raw:String,spoken:Bool=false){
        let s=raw.trim
        guard !s.isEmpty else{return}
        if !spoken {draft="";early?.cancel();prefix=""}
        if Commands.parse(s)==[Step(.stop)]{stop();return}
        if busy{rememberInterrupted()}
        if !interruptionContext.isEmpty {history.append(interruptionContext);interruptionContext=""}
        userTurn=s;actionsTaken=[]
        cancel();failure=nil;message="";busy=true;editing=false
        panel?.resignKey()
        let version=serial
        worker=Task{
            do {
                try await Task.sleep(for:.milliseconds(100))
                if let steps=Commands.parse(s) {
                    for st in steps {
                        do {try await run(st);actionsTaken.append(st.summary)}
                        catch let e as Failure {
                            guard !practice, (planner.installed || planner.transport != nil), e.message.hasPrefix("没找到「") || e.message.hasPrefix("没有找到应用") || e.message.hasPrefix("不支持该按键") else {throw e}
                            try await plan(steps.count==1 ? s : st.summary)
                        }
                    }
                } else {try await plan(s)}
                try Task.checkCancellation()
                history.append("用户："+s+"。操作："+actionsTaken.joined(separator:"、")+"。反馈："+message);history=Array(history.suffix(6))
            } catch {
                guard serial==version else{return}
                failure=error.localizedDescription;message=error.localizedDescription
            }
            guard serial==version else{return}
            capture.stop();marks.hidePointer();held=false;busy=false;modelRunning=false
            if !listening {editing=true}
            if !message.isEmpty && failure==nil {
                expiration=Task{try? await Task.sleep(for:.seconds(12));if !Task.isCancelled {message=""}}
            }
        }
    }
    func complete() async {await worker?.value}
    func plan(_ s:String) async throws {
        var log=[String]()
        for _ in 0..<16 {
            try await yieldForInput()
            let pid=Desktop.front?.processIdentifier
            guard planner.installed || planner.transport != nil else{throw Failure("请在终端运行 groundrise setup 配置 Responses API。")}
            let f=try await frame()
            let hits=try await labels(f)
            modelRunning=true
            let result=try await planner.next(goal:s,history:history,steps:log,frame:f,hits:hits,instructions:preference,fast:fast,practice:practice)
            modelRunning=false
            try Task.checkCancellation()
            if !practice && pid != Desktop.front?.processIdentifier {throw Failure("前台已切换，请重新发出指令。")}
            if result.action == .done || result.action == .ask {
                message=result.text;return
            }
            if log.last==result.summary && result.action != .wait && result.action != .scroll {throw Failure("操作没有进展，已暂停。")}
            try await run(result,proposed:f,seen:hits)
            log.append(result.summary);actionsTaken.append(result.summary)
            if [.circle,.arrow,.box,.note].contains(result.action){return}
        }
        throw Failure("已执行 16 步，请检查当前画面再继续。")
    }
    private func glide(to p:CGPoint) async throws {
        let origin=CGEvent(source:nil)?.location ?? p
        let n=[38,19,7][speed]
        defer{marks.hidePointer()}
        for i in 1...n {
            try await yieldForInput()
            let t=Double(i)/Double(n), f=t*t*(3-2*t)
            marks.pointer(CGPoint(x:origin.x+f*(p.x-origin.x),y:origin.y+f*(p.y-origin.y)))
            try await Task.sleep(for:.milliseconds(15))
        }
    }
    func run(_ given:Step,proposed:Frame?=nil,seen:[Hit]?=nil) async throws {
        try await yieldForInput()
        var st=given
        let refer=st.text=="$last"
        if refer{
            guard !previous.isEmpty else{throw Failure("请先指定一个目标。")}
            st.text=previous
        }
        let v=st.action
        let pid=Desktop.front?.processIdentifier ?? -1
        let fromModel=proposed != nil
        switch v {
        case .stop:stop();return
        case .wait:try await Task.sleep(for:.seconds(1));return
        case .clear:clear();message="";return
        case .style:marks.style(st.text);return
        case .note:
            let screen=(panel?.screen ?? NSScreen.main)?.visibleFrame.flipped ?? .zero
            let n=max(1,min(10,(st.text.count+21)/22))
            marks.mark(.note,CGRect(x:screen.midX-185,y:screen.minY+120+CGFloat(marks.windows.count%5)*68,width:370,height:CGFloat(n)*22+32),st.text);marked=true;return
        case .open:
            guard !practice else {throw Failure("练习中不会打开外部应用。")}
            let url=try Desktop.app(st.text)
            if fromModel || review || st.sensitive {try await confirm(st.summary)}
            try Task.checkCancellation()
            try await Desktop.open(url);forgetReference();clear()
            try await Task.sleep(for:.milliseconds(380));return
        case .read:
            let f=try await frame()
            message=try await f.recognize().prefix(35).map{$0.label}.joined(separator:" · ")
            if message.isEmpty{throw Failure("没有识别到文字。")};return
        default:break
        }
        if v.mutates && !canAct {throw Failure("请在设置中允许辅助功能，才能操作桌面。")}
        let f:Frame
        if let proposed {f=proposed} else {f=try await frame()}
        var target:Hit?, end:CGPoint?
        if v.targeted {
            let hits:[Hit]
            if let seen {hits=seen} else {hits=try await labels(f)}
            if refer,let (prior,hit)=lastReference,prior.matches(f,at:hit.rect.center) {
                target=hit
            } else if v == .drag,let pair=st.text.splitOnce("到"){
                target=try Hit.choose(pair.0,in:hits);end=try Hit.choose(pair.1,in:hits).rect.center
            } else {
                do {target=try Hit.choose(st.text,in:hits)}
                catch {
                    guard let x=st.x,let y=st.y else{throw error}
                    let pt=try f.location(x,y)
                    target=Hit(label:st.text,rect:CGRect(x:pt.x-10,y:pt.y-10,width:20,height:20))
                }
                if let x=st.endX,let y=st.endY {end=try f.location(x,y)}
            }
            if let target {
                previous=target.label;lastReference=(f,target)
                if [.circle,.box,.arrow].contains(v) {
                    marks.mark(v,target.rect);marked=true;message="";return
                }
            }
        }
        let p=target?.rect.center ?? (v == .scroll ? f.area.center : nil)
        guard v.mutates else {throw Failure("无法执行这个操作。")}
        let before = !practice && [.type,.key].contains(v) ? Desktop.focusedElement() : nil
        if !practice && (review || st.sensitive || fromModel || (target != nil && target?.label.token != st.text.token)) {
            if let target {marks.mark(.box,target.rect);marked=true}
            let app=Desktop.front?.localizedName ?? "当前应用"
            try await confirm(app+"  ·  "+st.summary+(target.map{$0.label != st.text ? " → "+$0.label : ""} ?? ""))
        }
        try Task.checkCancellation()
        clear()
        if let p {try await glide(to:p)}
        try await yieldForInput()
        let latest=try await frame()
        guard f.matches(latest,at:p),end.map({f.matches(latest,at:$0)}) ?? true else {throw Failure("画面已经改变，已停止这一步。")}
        if practice {
            guard v == .click,let p else {throw Failure("练习相册只支持单击按钮。")}
            try album.tap(CGPoint(x:p.x-f.area.minX,y:p.y-f.area.minY))
        } else {
            panel?.resignKey()
            if let p,let panel,panel.frame.flipped.contains(p){throw Failure("浮窗挡住了目标，请把它拖到另一侧。")}
            if v == .type || v == .key {try Desktop.verifyField(before)}
            try await Desktop.execute(st,p,end,speed:speed,pid:pid,interrupted:{self.held})
        }
        lastReference=nil
        try await Task.sleep(for:.milliseconds([570,340,180][speed]))
    }
}
