import AppKit
import Foundation
import AVFoundation

@MainActor final class LiveControl {
    unowned let s:Session
    let rt=Realtime()
    let speech=SpeechStream()
    let mic=LiveMicrophone()
    private var pump:Task<Void,Never>?
    private var boot:Task<Void,Never>?
    private var active:Task<Void,Never>?
    private var sendText:Task<Void,Never>?
    private var idle:Task<Void,Never>?
    private var turn=0
    private var sensorEpoch=0
    private var revision=0
    private var heardText=""
    private var dispatched=""
    private var transcriptComplete=false
    private var completedActions=[String]()
    private var nativeAudio=false
    private var speaking=false
    private var typing=false
    private var lastInference=Date.distantPast
    private var pendingAudio=[(Data,Float)]()
    private var lastSequence:UInt64=0
    private var cache:Connection?
    var trace:((String)->Void)?
    private var liveData:Bool{rt.ready && (s.listening || s.busy) && (s.canSee || s.practice)}
    init(_ session:Session){
        s=session
        rt.onDelta={ [weak self] str in
            guard let self,self.s.busy else{return}
            if str.hasPrefix("ANSWER ") {self.s.message=String(str.dropFirst(7))}
        }
        rt.onFailure={ [weak self] text in self?.fail(text) }
        rt.onRefresh={ [weak self] in self?.lastSequence=0 }
        rt.onLostTransport={ [weak self] in
            guard let self else{return}
            self.finishPump()
            self.s.connectionLabel=""
            guard self.s.listening,!self.s.busy else{return}
            let version=self.sensorEpoch
            Task { [weak self] in
                guard let self,self.s.listening,self.sensorEpoch==version else{return}
                do{
                    try await self.connect()
                    guard self.s.listening,self.sensorEpoch==version else{return}
                    if self.nativeAudio {self.rt.setMicrophone(true)}
                    self.startPump()
                    if !self.heardText.isEmpty && !self.transcriptComplete {self.rt.pushHypothesis(self.heardText);self.kick()}
                }catch{if self.sensorEpoch==version {self.fail(error.localizedDescription)}}
            }
        }
        rt.preview={ [weak self] step in
            guard let self, self.s.busy, !self.s.held,!self.s.practice,!self.s.targetingBackground,!self.s.systemPointer,
                  step.action.targeted,let x=step.x,let y=step.y else{return}
            guard let a=self.currentArea else{return}
            let p=CGPoint(x:a.minX+a.width*CGFloat(x)/1000,y:a.minY+a.height*CGFloat(y)/1000)
            self.s.marks.pointer(p)
        }
        rt.onSpeechStart={ [weak self] in self?.activity() }
        rt.onSpeechEnd={ [weak self] in self?.speaking=false }
        rt.onVoiceCommit={ [weak self] in
            guard let self else{return}
            self.transcriptComplete=true;self.revision+=1;self.kick()
        }
        rt.onStats={ [weak self] in
            if let self{self.s.uploadedFrames=self.rt.receivedFrames}
        }
        rt.onTrace={ [weak self] in self?.trace?($0) }
        speech.onTrace={ [weak self] event in self?.trace?(event)}
        speech.onActivity={ [weak self] in self?.activity() }
        speech.onPartial={ [weak self] str in self?.partial(str,final:false) }
        speech.onFinal={ [weak self] str in self?.partial(str,final:true) }
        speech.onError={ [weak self] msg in self?.fail(msg) }
        mic.onPCM={ [weak self] data,rms in self?.microphoneData(data,rms:rms) }
        mic.onError={ [weak self] text in self?.fail(text) }
        mic.onPartial={ [weak self] text in
            guard let self,self.nativeAudio else{return}
            self.partial(text,final:false)
        }
    }
    var currentArea:CGRect?
    func credentials()async throws->Connection {
        if rt.wire.simulated != nil {return Connection(endpoint:Connection.standard,model:Realtime.model,key:"")}
        if let cache{return cache}
        let connection=try await Gateway.shared.connection()
        cache=connection
        return connection
    }
    func connect()async throws {
        if rt.ready{return}
        s.connectionLabel="连接中"
        let scope=s.selected==nil ? "":"Only one window is shared. Use ordinary controls and shortcuts within it. Stay in the current tab and window."
        try await rt.start(credentials(),instructions:s.preference+" "+scope,fast:s.fast)
        s.connectionLabel="实时"
    }
    func startVoice(){
        if !s.practice && !s.canSee {s.listening=false;s.editing=true;s.message="请先在设置里允许屏幕录制，或打开练习相册。";return}
        boot?.cancel()
        let id=sensorEpoch
        boot=Task{[weak self] in
            guard let self else{return}
            do{
                try await self.prepareAudio(realMic:true)
                guard self.sensorEpoch==id,self.s.listening else{return}
            }catch{
                guard !Task.isCancelled,self.sensorEpoch==id else{return}
                self.fail(error.localizedDescription)
            }
        }
    }
    func prepareAudio(realMic:Bool)async throws{
        let c=try await credentials()
        guard c.endpoint==Connection.standard else {throw Failure("实时音频仅支持 OpenAI 官方接口。可切换至本机听写。")}
        nativeAudio=false;pendingAudio.removeAll()
        s.connectionLabel="连接中"
        async let link:Void=connect()
        async let transcription:Void=speech.start(c)
        if realMic {try await mic.start()}
        try await link
        startPump()
        do{try await transcription}
        catch {
            try Task.checkCancellation()
            speech.stop();nativeAudio=true
            rt.setMicrophone(true)
            s.connectionLabel="实时语音"
            trace?("speech.direct")
        }
        try Task.checkCancellation()
        let backlog=pendingAudio
        pendingAudio.removeAll()
        for pair in backlog {microphoneData(pair.0,rms:pair.1)}
        keepAlive()
    }
    func microphoneData(_ data:Data,rms:Float){
        guard s.listening else{return}
        s.audioLevel=max(min(1,sqrt(rms)*2.4),s.audioLevel*0.6)
        if speech.active && rt.ready {speech.append(data,rms:rms)}
        else if nativeAudio && rt.ready {rt.append(data)}
        else {
            pendingAudio.append((data,rms))
            if pendingAudio.count>100{pendingAudio.removeFirst()}
        }
    }
    private func keepAlive(){
        idle?.cancel()
        idle=Task{[weak self] in
            try? await Task.sleep(for:.seconds(180))
            guard let self,!Task.isCancelled,self.s.listening else{return}
            if self.s.busy {self.keepAlive();return}
            self.s.stop();self.s.message="长时间没有说话，已停止共享和聆听。"
        }
    }
    func activity(){
        guard s.listening else{return}
        keepAlive()
        if s.busy {s.cancel()}
        speaking=true;transcriptComplete=false;heardText="";dispatched="";completedActions=[]
        s.transcript="";s.message="";s.statusLine="";s.editing=false
        s.marks.hidePointer();typing=false
        trace?("voice.start")
    }
    func partial(_ input:String,final:Bool){
        guard s.listening else{return}
        let text=input.trim
        if text.isEmpty && final {speaking=false;return}
        if text.isEmpty{return}
        if !speaking && !transcriptComplete {activity()}
        guard !transcriptComplete || !final || text != heardText else{return}
        if !heardText.isEmpty && !text.token.hasPrefix(heardText.token) && text.token != heardText.token && s.busy {
            s.cancel();dispatched=""
        }
        heardText=text;s.transcript=text;transcriptComplete=final;revision+=1
        if final {speaking=false;mic.startLocalTurn()}
        trace?(final ? "voice.final":"voice.delta")
        sendText?.cancel()
        if final {kick();return}
        let start=revision
        sendText=Task{[weak self] in
            guard let self else{return}
            if !self.rt.ready{return}
            self.rt.pushHypothesis(text)
            if self.active==nil {
                let interval=max(0.0,0.6-Date().timeIntervalSince(self.lastInference))
                if interval>0 {try? await Task.sleep(for:.seconds(interval))}
                if !Task.isCancelled,self.revision==start{self.kick()}
            }
        }
    }
    private func kick(){
        guard s.listening,rt.ready,active==nil,!typing else{return}
        if !nativeAudio && heardText.isEmpty{return}
        if !transcriptComplete && heardText==dispatched{return}
        let token=turn
        active=Task{[weak self] in
            guard let self,self.turn==token else{return}
            self.s.busy=true;self.s.modelRunning=true;self.s.editing=false
            self.s.failure=nil;self.s.message="";self.s.panel?.resignKey()
            self.startPump()
            var processed=self.revision
            do{
                self.lastInference=Date()
                self.dispatched=self.heardText
                let goal=self.nativeAudio && self.transcriptComplete ? nil : self.transcriptComplete ? "[final] "+self.heardText : nil
                let context=self.completedActions.isEmpty ? "" : "本次说话中已执行："+self.completedActions.joined(separator:"、")
                try await self.drive(goal:goal,context:context,partial:!self.transcriptComplete,expected:processed)
            }catch {
                guard !Task.isCancelled,self.turn==token else{return}
                if self.transcriptComplete {self.s.message=error.localizedDescription;self.s.failure=error.localizedDescription;processed=self.revision}
            }
            guard self.turn==token,!Task.isCancelled else{return}
            self.active=nil;self.s.busy=false;self.s.modelRunning=false;self.s.held=false;self.s.marks.hidePointer()
            self.s.statusLine=""
            if self.revision != processed {self.kick()}
            else if self.transcriptComplete{self.s.transcript=""}
        }
    }
    func typed(_ goal:String,history:[String],actions:[String])async throws->Bool{
        guard try await credentials().endpoint==Connection.standard else{throw Failure("实时模式仅支持 OpenAI 官方地址。")}
        typing=true;s.modelRunning=true
        defer{typing=false;s.modelRunning=false}
        do {try await connect()}
        catch {try Task.checkCancellation();s.connectionLabel="";throw error}
        try Task.checkCancellation()
        completedActions=actions
        startPump()
        let context=(history.suffix(3)+actions).joined(separator:" · ")
        try await drive(goal:goal,context:context,partial:false,expected:revision)
        return true
    }
    func drive(goal:String?,context:String,partial:Bool,expected:Int)async throws{
        var detail=context
        while true {
            do {
                try await stepThrough(goal:goal,context:detail,partial:partial,expected:expected)
                return
            } catch is LostTransport {
                try Task.checkCancellation()
                guard !nativeAudio || goal != nil else{throw Failure("音频连接中断，请再说一次。")}
                s.statusLine="正在恢复连接"
                try await connect()
                try Task.checkCancellation()
                startPump()
                if partial {rt.pushHypothesis(heardText)}
                detail="恢复会话。下列输入可能已经生效，请先观察新画面，核对结果后再继续。已发出的操作："+completedActions.suffix(8).joined(separator:"、")+"。"+context
                trace?("transport.resumed")
            }
        }
    }
    private func stepThrough(goal:String?,context:String,partial:Bool,expected:Int)async throws{
        var pendingGoal=goal,prior="",observations=0
        var explanation=context
        while true {
            try Task.checkCancellation()
            try await s.yieldForInput()
            let pid=s.targetApp?.processIdentifier
            s.statusLine=prior.isEmpty ? "正在查看画面":"正在确认页面变化"
            let f=try await rt.synchronize(afterInput:!prior.isEmpty && observations==0){try await s.frame()}
            currentArea=f.area
            if partial && revision != expected{return}
            s.modelRunning=true
            var seen:[Hit]?
            if !s.practice && (!partial || !prior.isEmpty) {
                seen=try? await f.recognize()
                if let seen,!seen.isEmpty {rt.observe(f.landmarks(seen))}
                try Task.checkCancellation()
            }
            let result=try await rt.beginTurn(pendingGoal,context:explanation)
            pendingGoal=nil;explanation=""
            try Task.checkCancellation()
            s.modelRunning=false;s.marks.hidePointer()
            let step=result.action
            if !s.practice && pid != s.targetApp?.processIdentifier{
                rt.finishAction("Foreground changed. No action taken.")
                if s.selected != nil || s.held {throw Failure("已让你接管。")}
                continue
            }
            if step.action == .done {
                if partial{return}
                let message=step.text.trim
                if message=="HANDOFF" {fail(PrivateInput.message);return}
                if message=="WAIT" || message=="…" || message=="..." {
                    observations+=1
                    s.message=""
                    try await s.observeChange(from:f)
                    continue
                }
                s.message=message.hasPrefix("ANSWER ") ? String(message.dropFirst(7)):message
                return
            }
            if partial {
                let reversible:[Verb]=[.guide,.move,.scroll,.clear,.style]
                if !reversible.contains(step.action) || revision != expected && !heardText.token.hasPrefix(dispatched.token) {
                    rt.finishAction("Not applied. Await further input.");return
                }
            }
            prior=step.summary
            observations=0
            s.statusLine=step.progress
            s.message=""
            do {
                try await s.run(step,proposed:f,seen:seen)
                try Task.checkCancellation()
                if typing {s.record(step)}
                completedActions.append(step.summary)
                if completedActions.count>25{completedActions.removeFirst()}
                if step.action == .guide {
                    rt.finishAction("Annotations displayed by the client. They are intentionally excluded from screenshots.")
                }else{
                    rt.finishAction("Input dispatched: "+step.summary+". Its effect is unverified. Check the next image, use WAIT while loading, then continue.")
                }
                trace?("action."+step.action.rawValue)
            }catch is RefreshObservation {
                try Task.checkCancellation()
                s.marks.hidePointer()
                s.forgetReference()
                s.message=""
                s.statusLine="正在查看画面"
                rt.finishAction("The screen changed before dispatch. No input occurred. Use the newest screen to choose your next action for the original goal.")
                trace?("frame.reobserve")
                continue
            }catch {
                rt.finishAction("Not applied. "+error.localizedDescription)
                if error.localizedDescription == PrivateInput.message {fail(PrivateInput.message)}
                throw error
            }
            s.statusLine=""
            if partial || [.guide,.circle,.arrow,.box,.note,.clear,.style,.move].contains(step.action) {return}
        }
    }
    func startPump(){
        guard pump==nil else{return}
        let epoch=sensorEpoch
        pump=Task{[weak self] in
            guard let self else{return}
            var clock=ProcessInfo.processInfo.systemUptime
            var base=self.s.capture.sequence
            while !Task.isCancelled,self.sensorEpoch==epoch,self.liveData {
                let now=ProcessInfo.processInfo.systemUptime
                if !self.s.held && (self.s.practice || self.lastSequence==0 || self.lastSequence != self.s.capture.sequence){
                    do {
                        let f=try await self.s.frame()
                        try Task.checkCancellation()
                        self.currentArea=f.area
                        self.lastSequence=self.s.capture.sequence
                        try await self.rt.feed(f)
                    } catch {
                        if !Task.isCancelled && self.sensorEpoch==epoch {self.fail(error.localizedDescription)}
                        return
                    }
                }
                if now-clock>=1 {
                    let n=self.s.capture.sequence
                    self.s.localFrames=n>=base ? Int((Double(n-base)/(now-clock)).rounded()):0
                    base=n;clock=now
                }
                try? await Task.sleep(for:.milliseconds(self.s.practice ? 180 : 100))
            }
            if epoch==self.sensorEpoch {self.pump=nil}
        }
    }
    func finishPump(){
        sensorEpoch+=1;pump?.cancel();pump=nil;lastSequence=0
        s.localFrames=0
        rt.releasePixels();currentArea=nil
    }
    func finishedTurn(){
        s.statusLine=""
        if !s.listening {finishPump();rt.expireAfterIdle()}
    }
    func interrupt(){
        turn+=1;active?.cancel();active=nil;sendText?.cancel();typing=false;rt.interrupt()
        if !s.listening{finishPump()}
        s.statusLine=""
    }
    func mute(){
        boot?.cancel();boot=nil;idle?.cancel();sendText?.cancel()
        mic.stop();speech.stop();pendingAudio=[];speaking=false
        if nativeAudio {rt.setMicrophone(false)}
        if !typing && active != nil {interrupt();s.busy=false;s.modelRunning=false;s.marks.hidePointer()}
        if !typing {finishPump()}
        rt.expireAfterIdle()
    }
    func fail(_ reason:String){
        s.stop();s.failure=reason;s.message=reason
    }
    func close(){
        rt.close();cache=nil;currentArea=nil;finishPump();s.connectionLabel=""
        completedActions=[];heardText="";transcriptComplete=false;nativeAudio=false
    }
}
