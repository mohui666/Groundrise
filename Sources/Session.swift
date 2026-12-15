import SwiftUI
import AppKit

/// Internal signal to ask the model for a new decision using a fresh image.
/// It must not be presented as a terminal failure or replay a stale input.
struct RefreshObservation:Error {}

@MainActor final class Session:ObservableObject {
    @Published var draft=""
    @Published var liveMode=UserDefaults.standard.object(forKey:"liveMode") as? Bool ?? true {didSet{ UserDefaults.standard.set(liveMode,forKey:"liveMode") }}
    @Published var audioLevel:Float=0
    @Published var connectionLabel=""
    @Published var statusLine="" {didSet{if oldValue.isEmpty != statusLine.isEmpty {resize?()}}}
    @Published var localFrames=0
    @Published var uploadedFrames=0
    @Published var allowLiveAudio=false {didSet{resize?()}}
    @Published var showRates=UserDefaults.standard.bool(forKey:"showRates"){didSet{UserDefaults.standard.set(showRates,forKey:"showRates")}}
    lazy var live=LiveControl(self)
    var recording:Bool{listening && liveMode}
    var onAction:((Step)->Void)?
    var onStarted:((Step)->Void)?
    @Published var message="" {didSet{resize?()}}
    @Published var busy=false {didSet{resize?()}}
    @Published var listening=false {didSet{resize?()}}
    @Published var transcript="" {didSet{if oldValue.isEmpty != transcript.isEmpty {resize?()}}}
    @Published var practice=false {didSet{if practice {selected=nil};resize?()}}
    @Published var editing=true {didSet{resize?()}}
    @Published var marked=false
    @Published var held=false
    @Published var speed=UserDefaults.standard.object(forKey:"speed") as? Int ?? 1 {didSet{UserDefaults.standard.set(speed,forKey:"speed")}}
    @Published var fast=UserDefaults.standard.bool(forKey:"fast") {didSet{UserDefaults.standard.set(fast,forKey:"fast")}}
    @Published var preference=UserDefaults.standard.string(forKey:"preference") ?? "" {didSet{UserDefaults.standard.set(preference,forKey:"preference")}}
    @Published var shortcut=UserDefaults.standard.integer(forKey:"shortcut") {didSet{UserDefaults.standard.set(shortcut,forKey:"shortcut");bindKey?()}}
    var resize:(()->Void)?,hide:(()->Void)?,settings:(()->Void)?,bindKey:(()->Void)?,focus:(()->Void)?
    weak var panel:NSPanel?
    let voice=Voice(),capture=Capture(),marks=Marks(),album=Album()
    private var history=[String]()
    private var previous=""
    private var worker:Task<Void,Never>?
    private var serial=0
    private var lastInput=Date.distantPast
    private var expiration:Task<Void,Never>?
    @Published var selected:WindowBinding? {
        didSet{
            guard oldValue != selected else{return}
            stop()
            capture.binding=selected
        }
    }
    @Published var systemPointer=false {didSet{if oldValue != systemPointer {stop()}}}
    var targetApp:NSRunningApplication? {if let selected{return NSRunningApplication(processIdentifier:selected.pid)};return Desktop.front}
    var targetingBackground:Bool {selected.map{!$0.inFront} ?? false}
    var compact:Bool { !editing && (busy || listening) }
    var canSee:Bool {practice || CGPreflightScreenCaptureAccess()}
    var canAct:Bool {practice || AXIsProcessTrusted()}
    @Published var modelRunning=false
    var failure:String?
    private var actionsTaken=[String]()
    private var userTurn=""
    private var lastReference:TargetProof?
    var interruptionContext=""
    func forgetReference(){previous="";lastReference=nil}
    func labels(_ f:Frame)async throws->[Hit]{
        try await f.recognize()
    }
    init(){
        voice.failed={ [weak self] s in self?.listening=false;self?.message=s;self?.editing=true }
        voice.partial={ [weak self] s in self?.hear(s) }
        voice.commit={ [weak self] s in self?.heard(s) }
        marks.changed={ [weak self] visible in self?.marked=visible }
        album.changed={ [weak self] in self?.clear() }
    }
    func link(){
        guard !busy,!listening else{return}
        Task {do{_=try await Gateway.shared.connection(interactive:true);message="已连接，可以继续操作。"}catch{message=error.localizedDescription}}
    }
    func microphone(){
        if listening {mute();editing=true;focus?();return}
        if liveMode && !UserDefaults.standard.bool(forKey:"liveVoiceConsent") {
            allowLiveAudio=true
            return
        }
        enableMicrophone()
    }
    func enableMicrophone(){
        allowLiveAudio=false
        listening=true;editing=false;message="";transcript=""
        if liveMode{live.startVoice()}else{voice.start()}
    }
    func mute(){
        voice.stop();live.mute();listening=false;transcript="";audioLevel=0
        if !busy {capture.stop()}
    }
    func hear(_ s:String){
        if transcript.isEmpty && busy {rememberInterrupted();cancel()}
        transcript=s
    }
    func heard(_ s:String){
        transcript=""
        submit(s,spoken:true)
    }
    func clear(){marks.clear();marked=false}
    func cancel(){
        live.interrupt()
        serial+=1;worker?.cancel();worker=nil;expiration?.cancel()
        if !recording {capture.stop()};marks.hidePointer();busy=false;held=false;modelRunning=false;lastInput = .distantPast
    }
    func stop(){
        failure=nil;cancel();mute();live.close();lastPointer=nil;capture.stop();clear();allowLiveAudio=false;statusLine="";editing=true;message="";forgetReference();history=[];actionsTaken=[];userTurn="";interruptionContext=""
    }
    func takeover(){
        guard busy,!practice,!targetingBackground else{return}
        lastInput=Date();held=true
    }
    func yieldForInput() async throws {
        while Date().timeIntervalSince(lastInput)<1.15 {try await Task.sleep(for:.milliseconds(80))}
        try Task.checkCancellation();held=false
    }
    func frame() async throws -> Frame {
        if practice{
            // Changes in the strip can re-size the panel on the next main queue
            // turn. Don't bind a visual target to the previous window origin.
            if (panel as? Bar)?.sizing==true {await Task.yield()}
            panel?.contentView?.layoutSubtreeIfNeeded()
            album.displayIfNeeded()
            return try album.capture()
        }
        do {
            try selected?.requireAvailable()
            try PrivateInput.check(Desktop.focusedElement(selected))
            return try await capture.frame()
        }catch{
            if error.localizedDescription == PrivateInput.message {live.fail(PrivateInput.message)}
            throw error
        }
    }
    func rememberInterrupted(){
        interruptionContext="上一条要求："+userTurn+"，已执行："+actionsTaken.joined(separator:"、")+"。用户随后打断了任务。"
    }
    func submit(_ raw:String,spoken:Bool=false){
        let s=raw.trim
        guard !s.isEmpty else{return}
        if !spoken {draft=""}
        if busy{rememberInterrupted()}
        if !interruptionContext.isEmpty {history.append(interruptionContext);interruptionContext=""}
        userTurn=s;actionsTaken=[]
        cancel();failure=nil;message="";busy=true;editing=false
        panel?.resignKey()
        let version=serial
        worker=Task{
            do {
                if practice {try await Task.sleep(for:.milliseconds(45))} else {await Task.yield()}
                try await plan(s)
                try Task.checkCancellation()
                history.append("用户："+s+"。操作："+actionsTaken.joined(separator:"、")+"。反馈："+message);history=Array(history.suffix(6))
            } catch {
                guard serial==version else{return}
                failure=error.localizedDescription;message=error.localizedDescription
            }
            guard serial==version else{return}
            live.finishedTurn();if !recording {capture.stop()};marks.hidePointer();held=false;busy=false;modelRunning=false
            if !listening {editing=true}
            if !message.isEmpty && failure==nil {
                expiration=Task{try? await Task.sleep(for:.seconds(12));if !Task.isCancelled {message=""}}
            }
        }
    }
    func complete() async {await worker?.value}
    func plan(_ s:String) async throws {
        guard canSee else{throw Failure("请先在设置里允许屏幕录制，才能和模型共享画面。")}
        _=try await live.typed(s,history:history,actions:actionsTaken)
    }
    func record(_ step:Step){actionsTaken.append(step.summary)}
    private var lastPointer:CGPoint?
    private func glide(to p:CGPoint) async throws {
        let origin=lastPointer ?? panel?.frame.flipped.center ?? p
        let n=[24,7,2][speed]
        defer{marks.hidePointer()}
        for i in 1...n {
            try await yieldForInput()
            let t=Double(i)/Double(n), f=t*t*(3-2*t)
            let point=CGPoint(x:origin.x+f*(p.x-origin.x),y:origin.y+f*(p.y-origin.y))
            lastPointer=point;marks.pointer(point)
            try await Task.sleep(for:.milliseconds(15))
        }
    }
    func run(_ given:Step,proposed:Frame?=nil,seen:[Hit]?=nil) async throws {
        try await yieldForInput()
        var st=given
        let numbered=st.action.targeted ? try marks.reference(st.text):nil
        let refer=st.action.targeted && st.text=="$last"
        if let numbered {st.text=numbered.hit.label}
        else if refer{
            guard !previous.isEmpty else{throw Failure("请先指定一个目标。")}
            st.text=previous
        }
        let v=st.action
        let pid=targetApp?.processIdentifier ?? -1
        if !practice {try selected?.requireAvailable()}
        onStarted?(st)
        switch v {
        case .guide:
            guard st.validModelAction,let items=st.items,let frame=proposed else {throw Failure("标注目标不可用。")}
            let hits:[Hit]
            if let seen {hits=seen}else{hits=try await labels(frame)}
            var resolved=[(GuideItem,Hit)]()
            var guide=GuideContext.make(frame,hits:hits,practice:practice,album:album,panel:panel,pid:pid,binding:selected)
            for item in items {
                try Task.checkCancellation()
                let hint:CGPoint?
                if let x=item.x,let y=item.y {hint=try frame.location(x,y)}else{hint=nil}
                if item.shape == .note {
                    let point=hint ?? frame.area.center
                    resolved.append((item,Hit(label:item.target,rect:CGRect(origin:point,size:CGSize(width:1,height:1)))))
                } else if !practice,let hit=Locator.visibleText(item.target,in:hits,hint:hint) {
                    resolved.append((item,hit))
                } else if !practice,let ax=await VisibleControls.find(item.target,pid:pid,area:frame.area) {
                    guide.controls.append(ax.rect)
                    resolved.append((item,ax))
                }else {
                    let hit=try await Locator.resolve(item.target,frame:frame,seen:hits,hint:hint)
                    resolved.append((item,hit))
                }
            }
            try Task.checkCancellation()
            let current=try await self.frame()
            try Task.checkCancellation()
            guard (practice || targetApp?.processIdentifier==pid),resolved.allSatisfy({$0.0.shape == .note || frame.matches(current,at:$0.1.rect.center)}) else {throw RefreshObservation()}
            if st.replace != false {clear()}
            let base=marks.nextNumber
            let targets=resolved.map{guide.bounds(for:$0.1)}
            for (index,pair) in resolved.enumerated(){
                let (item,hit)=pair
                let proof=item.shape == .note ? nil:TargetProof(frame,hit)
                if let proof {previous=hit.label;lastReference=proof}
                marks.mark(item.shape,targets[index],item.shape == .note ? item.caption:hit.label,caption:item.caption,order:resolved.count>1 || base>1 ? index+base:nil,avoiding:targets,proof:proof,context:guide)
            }
            message="";onAction?(st);return
        case .clear:clear();message="";return
        case .style:marks.style(st.text);return
        case .note:
            let screen=(panel?.screen ?? NSScreen.main)?.visibleFrame.flipped ?? .zero
            let n=max(1,min(10,(st.text.count+21)/22))
            marks.mark(.note,CGRect(x:screen.midX-185,y:screen.minY+120+CGFloat(marks.windows.count%5)*68,width:370,height:CGFloat(n)*22+32),st.text);marked=true;return
        default:break
        }
        if v.mutates && v != .move && !canAct {throw Failure("请在设置中允许辅助功能，才能操作桌面。")}
        let f:Frame
        if let proposed {f=proposed} else {f=try await frame()}
        var target:Hit?, end:CGPoint?,discovered=seen ?? []
        if v.targeted {
            let hint:CGPoint?
            if let x=st.x,let y=st.y {hint=try f.location(x,y)}else{hint=nil}
            if let prior=numbered ?? (refer ? lastReference:nil) {
                guard prior.matches(f) else{throw RefreshObservation()}
                target=prior.hit
            }
            if target==nil && !practice,v != .drag,let seen {
                target=Locator.visibleText(st.text,in:seen,hint:hint)
            }
            if target==nil && !practice,let hint {
                target=Hit(label:st.text,rect:CGRect(x:hint.x-1,y:hint.y-1,width:2,height:2),inferred:true)
                if let x=st.endX,let y=st.endY {end=try f.location(x,y)}
            }
            if target==nil && !practice && v != .drag {
                target=await VisibleControls.find(st.text,pid:pid,area:f.area)
            }
            try Task.checkCancellation()
            if target==nil {
            let hits:[Hit]
            if let seen {hits=seen} else {hits=try await labels(f)}
            discovered=hits
            if v == .drag,let pair=st.text.splitOnce("到"){
                target=try Hit.choose(pair.0,in:hits);end=try Hit.choose(pair.1,in:hits).rect.center
            } else {
                target=try await Locator.resolve(st.text,frame:f,seen:hits,hint:hint)
                if let x=st.endX,let y=st.endY {end=try f.location(x,y)}
            }
            }
            try Task.checkCancellation()
            if let target {
                previous=target.label;lastReference=TargetProof(f,target)
                if [.circle,.box,.arrow].contains(v) {
                    let context=GuideContext.make(f,hits:discovered,practice:practice,album:album,panel:panel,pid:pid,binding:selected)
                    marks.mark(v,context.bounds(for:target),target.label,proof:lastReference,context:context);marked=true;message="";onAction?(st);return
                }
            }
        }
        let p=target?.rect.center ?? (v == .scroll ? f.area.center : nil)
        guard v.mutates else {throw Failure("无法执行这个操作。")}
        let before = !practice && [.type,.key].contains(v) ? Desktop.focusedElement(selected) : nil
        try Task.checkCancellation()
        clear()
        if let p {
            if !practice,(selected==nil || systemPointer),let bar=panel as? Bar,bar.frame.flipped.contains(p) {
                bar.position=p.x<f.area.midX ? 2:0;bar.adjust(self)
            }
            if !systemPointer && !targetingBackground {try await glide(to:p)}
        }
        try await yieldForInput()
        let latest=try await frame()
        try Task.checkCancellation()
        let stableField = (v == .type || v == .key) && before != nil && f.area==latest.area
        guard stableField || f.matches(latest,at:p),end.map({f.matches(latest,at:$0)}) ?? true else {
            if practice && CommandLine.arguments.contains("--self-test"){print("STALE",f.area,latest.area,FrameDelta.change(f.signature(around:p),latest.signature(around:p)))}
            throw RefreshObservation()
        }
        if v == .move,!systemPointer,let p{marks.pinPointer(p);onAction?(st);return}
        let tick=capture.sequence
        if practice {
            guard v == .click,let p else {throw Failure("练习相册只支持单击按钮。")}
            try album.tap(CGPoint(x:p.x-f.area.minX,y:p.y-f.area.minY))
        } else {
            panel?.resignKey()
            if (selected==nil || systemPointer),let p,let panel,panel.frame.flipped.contains(p){throw Failure("浮窗挡住了目标，请把它拖到另一侧。")}
            if v == .type || v == .key {try Desktop.verifyField(before,binding:selected,shortcut:v == .key)}
            try await Desktop.execute(st,p,end,speed:speed,pid:pid,binding:selected,systemPointer:systemPointer,halo:{self.marks.halo(at:$0,pressed:$1)},interrupted:{self.held})
        }
        if let end {lastPointer=end}
        forgetReference();onAction?(st)
        if practice {album.displayIfNeeded();await Task.yield()}else{try await settle(after:tick)}
    }
    func observeChange(from image:Frame)async throws{
        let start=ProcessInfo.processInfo.systemUptime
        let baseline=image.signature()
        var tick=capture.sequence
        repeat {
            try await Task.sleep(for:.milliseconds(75))
            if practice || capture.sequence != tick {
                tick=capture.sequence
                let updated=try await frame()
                if FrameDelta.change(baseline,updated.signature())>0.009 {break}
            }
        }while ProcessInfo.processInfo.systemUptime-start<1.4
    }
    func settle(after tick:UInt64)async throws {
        let start=ProcessInfo.processInfo.systemUptime
        let budget=[0.36,0.19,0.11][speed]
        var last=tick
        while ProcessInfo.processInfo.systemUptime-start<budget {
            try await Task.sleep(for:.milliseconds(16))
            let next=capture.sequence
            if next != tick && next==last {break}
            last=next
        }
        if speed==0 {try await Task.sleep(for:.milliseconds(100))}
    }
}
