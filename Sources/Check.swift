import AppKit
import AVFoundation
import Speech

@MainActor func selfTest(_ s:Session) async {
    setbuf(stdout,nil)
    var count=0
    func check(_ value:Bool,_ name:String)throws {
        guard value else{throw Failure(name+" "+(s.failure ?? ""))}
        print("PASS",name);count+=1
    }
    func verifyDispatch()async throws{
        let rt=s.live.rt
        var requests=[String]()
        var id=0
        rt.wire.simulated={msg in
            @MainActor func event(_ data:Packet){rt.wire.onPacket?(StreamEvent(data))}
            switch msg["type"] as? String {
            case "session.update":event(["type":"session.updated"])
            case "conversation.item.create":
                guard let item=msg["item"] as? Packet else{return}
                if let parts=item["content"] as? [Packet],let text=parts.first?["text"] as? String{requests.append(text)}
                event(["type":"conversation.item.added","item":item])
            case "response.create":
                id+=1
                let name="r"+String(id)
                event(["type":"response.created","response":["id":name]])
                let output:Packet
                if id==9 {
                    output=["type":"function_call","call_id":"stale_"+name,"name":"mouse","arguments":#"{"action":"click","text":"收藏"}"#]
                }else if id==6 || id==7 || id==10 {
                    output=["type":"function_call","call_id":"click_"+name,"name":"mouse","arguments":#"{"action":"click","text":"下一张"}"#]
                }else{
                    output=["type":"message","content":[["type":"output_text","text":"已收到"]]]
                }
                event(["type":"response.done","response":["id":name,"status":"completed","output":[output]] as Packet])
            default:break
            }
        }
        defer{s.stop();rt.wire.simulated=nil}
        for text in ["打开一个应用","点击下一张","画箭头","停止","你好"]{
            s.submit(text)
            await s.complete()
            try check(s.failure==nil && requests.last?.hasSuffix(text)==true && s.message=="已收到" && s.album.index==0,"model receives "+text)
        }
        try check(requests.count==5 && id==5,"no local command interception")
        s.submit("连续点两次下一张")
        await s.complete()
        try check(s.failure==nil && s.album.index==2 && id==8,"two identical mouse calls both reach the album")
        s.album.index=0;s.album.favorites=[];s.album.needsDisplay=true
        var refreshed=false
        s.onStarted={step in
            if step.text=="收藏" {s.album.favorites=[0];s.album.needsDisplay=true}
        }
        s.live.trace={if $0=="frame.reobserve" {refreshed=true}}
        s.submit("如果画面变化，请继续看新画面")
        await s.complete()
        s.onStarted=nil;s.live.trace=nil
        try check(refreshed && s.failure==nil && s.album.index==1 && s.album.favorites==Set([0]) && id==11,"stale click skipped and new screen handled in the same task")
        s.album.index=0;s.album.favorites=[];s.album.needsDisplay=true
    }
    func exercise(_ step:Step)async throws{try await s.run(step);try check(s.failure==nil,step.summary)}
    do {
        try await Task.sleep(for:.milliseconds(500))
        if CommandLine.arguments.contains("--connect-live-check") {
            guard CommandLine.arguments.contains("--realtime"),!CommandLine.arguments.contains("--model") else {throw Failure("请选择 Realtime 实测。")}
            let alert=NSAlert()
            alert.messageText="连接并实测 Realtime"
            alert.informativeText="GroundriseLink 需要读取你已保存的 API Key。只用练习相册和合成中文语音，按 API 用量计费。\n\n若系统弹出钥匙串提示，请核对 GroundriseLink 和 Groundrise Responses API。选择「始终允许」可记住这个组件。"
            alert.addButton(withTitle:"连接并实测")
            alert.addButton(withTitle:"暂不连接")
            NSApp.activate(ignoringOtherApps:true)
            guard alert.runModal() == .alertFirstButtonReturn else{throw Failure("用户取消连接。")}
            _=try await Gateway.shared.connection(interactive:true)
            print("LINK ready")
        }
        let conf=Realtime.config("",fast:false)["session"] as! Packet
        let tools=(conf["tools"] as! [Packet]).compactMap{$0["name"] as? String}
        try check(tools==["mouse","keyboard","screen_guide"],"three tools only")
        try check((try Keyboard.parse("⌘⇧S")).0==1,"shortcut")
        let duplicate=Hit(label:"同名",rect:.zero)
        try check((try? Hit.choose("同名",in:[duplicate,duplicate]))==nil,"ambiguous target")
        let initial=try s.album.capture()
        let hits=try await initial.recognize()
        print("OCR",hits.map{$0.label})
        print("PERMISSIONS",CGPreflightScreenCaptureAccess(),AXIsProcessTrusted(),"mic",AVCaptureDevice.authorizationStatus(for:.audio).rawValue,"speech",SFSpeechRecognizer.authorizationStatus().rawValue)
        try check(try initial.location(500,500)==initial.area.center,"coordinates")
        try check((try? initial.location(-1,10))==nil,"invalid coordinates")
        let rescued=try await Locator.resolve("下一张",frame:initial,seen:hits)
        try check(s.album.buttons[1].offsetBy(dx:initial.area.minX,dy:initial.area.minY).contains(rescued.rect.center) && rescued.label=="下一张","recover missed label with exact ROI mapping")
        try await exercise(Step(.circle,"收藏"))
        try check(s.marks.windows.count==1 && !s.album.favorite,"guide")
        try await exercise(Step(.click,"$last"))
        try check(s.album.favorite && s.marks.windows.isEmpty,"click changed state")
        let after=try s.album.capture()
        try check(!initial.matches(after,at:CGPoint(x:after.area.minX+426,y:after.area.minY+139)),"stale target")
        try await exercise(Step(.click,"下一张"));try await exercise(Step(.click,"收藏"))
        try check(s.album.index==1 && s.album.favorites==Set([0,1]),"reobserve")
        try await exercise(Step(.click,"取消收藏"))
        try check(s.album.favorites==Set([0]),"remove")
        try await exercise(Step(.arrow,"上一张"))
        try await exercise(Step(.box,"下一张"))
        try await exercise(Step(.note,"测试"))
        try await exercise(Step(.style,"背景蓝色"))
        try check(s.marks.windows.count==3,"overlay")
        try await exercise(Step(.clear))
        try check(s.marks.windows.isEmpty,"cleared")
        let guide=GuideRequest(items:[
            GuideItem(shape:.arrow,target:"收藏",caption:"把当前照片加入收藏，方便下次找到它。",x:881,y:821),
            GuideItem(shape:.box,target:"下一张",caption:"切换到下一张照片。",x:700,y:823)
        ],replace:true)
        let beforeGuide=try await s.frame()
        try await s.run(try guide.step(),proposed:beforeGuide)
        let cards=s.marks.windows.compactMap{$0.contentView as? Ink}
        try check(cards.count==2 && cards.map{$0.order}==[1,2] && !cards[0].card.intersects(cards[1].card),"numbered guide")
        let actual=s.album.buttons.map{$0.offsetBy(dx:beforeGuide.area.minX,dy:beforeGuide.area.minY)}
        try check(cards[0].layout?.target.contains(actual[2])==true && cards[1].layout?.target.contains(actual[1])==true,"outline clears full control")
        try check(cards.allSatisfy{!$0.card.intersects(s.panel!.frame.flipped)},"side cards clear entire practice window")
        try check(s.marks.windows.allSatisfy{$0.ignoresMouseEvents && !$0.canBecomeKey},"overlay click through")
        s.message="一段提示文字，用于检查切换展示状态时已有的标注能否继续指向同一个位置。"
        try await Task.sleep(for:.milliseconds(120))
        try check(try s.album.capture().area==beforeGuide.area,"stable album geometry")
        s.message=""
        try await exercise(Step(.click,"第二个"))
        try check(s.album.index==2,"numbered reference")
        try await exercise(Step(.click,"上一张"))
        try await s.run(try guide.step(),proposed:try s.album.capture())
        s.marks.hovered=s.marks.windows.first;s.marks.removeHovered()
        try check(s.marks.windows.count==1 && s.marked,"remove one card")
        try check((try? s.marks.reference("第一个"))==nil,"dismissed reference")
        s.clear()
        try await exercise(Step(.click,"上一张"))
        try await verifyDispatch()
        s.stop()
        try check(!s.busy && !s.listening && !s.live.rt.active,"stop clears session")
        try check(try Connection.url("https://example.org/v1").absoluteString=="https://example.org/v1/responses","Responses base URL")
        try check((try? Connection.url("http://example.org/v1"))==nil,"reject plaintext")
        try check((try? Connection.url("https://example.org/v1?key=x"))==nil,"reject URL key")
        try check((try? Responses.text(Data(),401))==nil,"API 401")
        try check((try? Responses.text(Data(),429))==nil,"API 429")
        try check((try? Responses.text(Data(#"{"status":"incomplete","output_text":"partial"}"#.utf8),200))==nil,"incomplete response")
        s.stop();s.album.index=0;s.album.needsDisplay=true
        #if GR_VALIDATION
        if CommandLine.arguments.contains("--render") {try await Validation.render(s)}
        if CommandLine.arguments.contains("--mic") {try await Validation.microphone(s)}
        if CommandLine.arguments.contains("--desktop") {try await Validation.desktop(s)}
        #endif
        if CommandLine.arguments.contains("--realtime") || CommandLine.arguments.contains("--voice") {
            s.stop();s.album.index=0;s.album.favorites=[];s.album.needsDisplay=true
            let start=Date()
            var signals=[String]()
            s.live.trace={event in
                print(String(format:"%6.2f",Date().timeIntervalSince(start)),event)
                signals.append(event)
            }
            if CommandLine.arguments.contains("--realtime") {
                func live(_ text:String)async throws{
                    s.busy=true;s.editing=false
                    defer{s.busy=false;s.live.finishedTurn();s.editing=true}
                    try check(try await s.live.typed(text,history:[],actions:[]),"Realtime request")
                    if !s.message.isEmpty {print("REPLY",s.message.prefix(100))}
                }
                try await live("我要把这张照片留下来，也想切换到其他照片。请用箭头标出收藏和下一张，各写一句中文用途，先不要点。")
                let all=s.marks.windows.compactMap{$0.contentView as? Ink}
                print("MARKS",all.map{[$0.text,$0.caption]})
                try check(!s.album.favorite && s.album.index==0 && all.count==2 && all.allSatisfy{!$0.caption.isEmpty},"real Realtime guide without clicking")
                try check(all.allSatisfy{v in v.layout.map{l in s.album.buttons.suffix(2).contains(where:{$0.offsetBy(dx:initial.area.minX,dy:initial.area.minY).contains(l.target.center)})} ?? false},"guide positions")
                try check(s.live.rt.receivedFrames>0 && s.live.rt.deltaCount>0,"frame ack and streamed tool arguments")
                s.clear()
                try await live("现在帮我单击一下下一张，执行后用一句话告诉我目前照片的标题。")
                try check(s.album.index==1 && !s.message.isEmpty,"Realtime click and re-observation")
                let before=s.live.rt.receivedFrames
                let flowing=Task{try await live("只用文字简短描述你现在看到的风景和光线，分三句。")}
                for _ in 0..<300 {
                    if s.live.rt.state == .responding {break}
                    try await Task.sleep(for:.milliseconds(10))
                }
                s.album.index=2;s.album.needsDisplay=true
                try await flowing.value
                print("DUPLEX frames",s.live.rt.midResponseFrames,"acks",s.live.rt.midResponseAck)
                try check(s.live.rt.receivedFrames>before && s.live.rt.midResponseAck>0,"images received during response")
                let dropped=Task{try await live("请先解释如何切换照片，再介绍所有可用的按钮。")}
                for _ in 0..<300 {
                    if s.live.rt.state == .responding {break}
                    try await Task.sleep(for:.milliseconds(10))
                }
                s.cancel()
                try check((try? await dropped.value)==nil,"cancel actual generation")
                try await live("改主意了，只说出当前照片标题，不要操作。")
                try check(!s.message.isEmpty && s.album.index==2,"new instruction after cancel")
            }
            if CommandLine.arguments.contains("--voice") {
                guard let i=CommandLine.arguments.firstIndex(of:"--voice"),i+1<CommandLine.arguments.count else {throw Failure("需要语音测试 WAV")}
                let file=try AVAudioFile(forReading:URL(fileURLWithPath:CommandLine.arguments[i+1]))
                let audio=file.processingFormat
                let bridge=try AudioFormatBridge(audio)
                guard audio.channelCount==1,file.length>0,Double(file.length)/audio.sampleRate<30 else {throw Failure("请使用 30 秒内的单声道 WAV")}
                let size=AVAudioFrameCount(audio.sampleRate/20)
                let buffer=AVAudioPCMBuffer(pcmFormat:audio,frameCapacity:size)!
                s.stop();s.listening=true;s.editing=false
                s.album.index=0;s.album.favorites=[];s.album.needsDisplay=true
                signals.removeAll()
                try await s.live.prepareAudio(realMic:false)
                let stream=s.live.speech.active
                print("VOICE",stream ? "incremental":"direct")
                let t=Date()
                while file.framePosition<file.length && s.listening {
                    try file.read(into:buffer,frameCount:size)
                    guard let (data,rms)=bridge.pcm(buffer) else {throw Failure("语音转码失败")}
                    s.live.microphoneData(data,rms:rms)
                    let remaining=Double(file.framePosition)/audio.sampleRate-Date().timeIntervalSince(t)
                    if remaining>0 {try await Task.sleep(for:.seconds(remaining))}
                }
                print("VOICE_INPUT_END",Date().timeIntervalSince(t))
                for _ in 0..<18 {
                    s.live.microphoneData(Data(count:2400),rms:0)
                    try await Task.sleep(for:.milliseconds(50))
                }
                for _ in 0..<350 {
                    if !s.listening || (!s.busy && (signals.contains("voice.final") || !stream && !s.marks.windows.isEmpty)) {break}
                    try await Task.sleep(for:.milliseconds(100))
                }
                print("VOICE_RESULT",s.live.speech.partialCount,"parts",s.marks.windows.count,"annotations",s.message.prefix(100))
                try check(stream && s.live.speech.partialCount>0 && signals.contains("voice.final"),"incremental speech")
                try check(!s.album.favorite && s.album.index==0 && !s.marks.windows.isEmpty,"voice guide without click")
                if let step=signals.firstIndex(where:{$0.hasPrefix("action.")}),let end=signals.firstIndex(of:"voice.final"){print("EARLY_ACTION",step<end)}
                s.mute()
                try check(!s.listening && !s.live.speech.active && !s.live.mic.running,"mute")
            }
        }
        print("OK",count);s.stop();exit(0)
    }catch{print("FAIL",error.localizedDescription);s.stop();exit(1)}
}
