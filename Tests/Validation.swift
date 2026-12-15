import AppKit
import AVFoundation
import Speech
import ScreenCaptureKit

// Compiled only by validate-local.sh. Deliberately cannot send the desktop or
// microphone to any API. All input is restricted to our standalone test window.
@MainActor enum Validation {
    static func require(_ value:Bool,_ what:String)throws {
        guard value else{throw Failure("Validation failed: "+what)}
        print("PASS",what)
    }
    static func render(_ s:Session)async throws{
        guard let panel=s.panel as? Bar else{throw Failure("missing panel")}
        s.stop();s.practice=true
        s.marks.style("背景黑色")
        s.album.index=0;s.album.favorites=[];s.album.needsDisplay=true
        panel.adjust(s)
        try await Task.sleep(for:.milliseconds(160))
        func draw(_ file:String)throws{
            let views=([panel as NSPanel]+s.marks.windows).compactMap{p->(CGRect,NSBitmapImageRep)? in
                guard let v=p.contentView else{return nil}
                v.layoutSubtreeIfNeeded();v.displayIfNeeded()
                guard let rep=v.bitmapImageRepForCachingDisplay(in:v.bounds) else{return nil}
                v.cacheDisplay(in:v.bounds,to:rep)
                return (p.frame,rep)
            }
            try require(views.count==1+s.marks.windows.count,"rendered display layers")
            let bounds=views.reduce(CGRect.null){$0.union($1.0)}.insetBy(dx:-18,dy:-18).integral
            let b=NSBitmapImageRep(bitmapDataPlanes:nil,pixelsWide:Int(bounds.width)*2,pixelsHigh:Int(bounds.height)*2,bitsPerSample:8,samplesPerPixel:4,hasAlpha:true,isPlanar:false,colorSpaceName:.deviceRGB,bytesPerRow:0,bitsPerPixel:0)!
            let ctx=NSGraphicsContext(bitmapImageRep:b)!
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current=ctx
            ctx.cgContext.scaleBy(x:2,y:2)
            ctx.cgContext.translateBy(x:-bounds.minX,y:-bounds.minY)
            NSGradient(colors:[NSColor(hex:0xd4e0f1),NSColor(hex:0x9cbce5)])!.draw(in:bounds,angle:22)
            for (r,rep) in views {rep.draw(in:r,from:.zero,operation:.sourceOver,fraction:1,respectFlipped:false,hints:nil)}
            ctx.flushGraphics()
            NSGraphicsContext.restoreGraphicsState()
            guard let png=b.representation(using:.png,properties:[:]) else{throw Failure("render failed")}
            try png.write(to:URL(fileURLWithPath:".build/validation/"+file+".png"))
        }
        let q=GuideRequest(items:[
            GuideItem(shape:.arrow,target:"收藏",caption:"把这张照片加入收藏，方便下次找到。",x:883,y:826),
            GuideItem(shape:.box,target:"下一张",caption:"看看相册里的下一张风景。",x:700,y:827)
        ],replace:true)
        try await s.run(try q.step(),proposed:try await s.frame())
        try await Task.sleep(for:.milliseconds(100))
        try draw("hints")
        s.busy=true;s.editing=false;s.statusLine="正在标注"
        try await Task.sleep(for:.milliseconds(150))
        try draw("working")
        s.busy=false;s.statusLine="";s.editing=true;s.clear();s.allowLiveAudio=true
        try await Task.sleep(for:.milliseconds(150))
        try draw("consent")
        s.allowLiveAudio=false
        s.stop()
        try await Task.sleep(for:.milliseconds(150))
    }
    static func microphone(_ s:Session)async throws{
        guard AVCaptureDevice.authorizationStatus(for:.audio) == .authorized else {
            print("SKIP mic permission is not granted");return
        }
        let m=LiveMicrophone()
        var n=0,bytes=0
        // Count packets in memory only. No output file and no network sink.
        m.onPCM={data,_ in n+=1;bytes+=data.count}
        defer{m.stop()}
        try await m.start()
        try await Task.sleep(for:.milliseconds(750))
        m.stop()
        let last=n
        try await Task.sleep(for:.milliseconds(160))
        print("MIC",n,"buffers,",bytes,"bytes (discarded)")
        try require(n>2 && bytes>9000 && n==last && !m.running,"microphone capture and release")
    }
    static func desktop(_ s:Session)async throws{
        guard s.canSee,CGPreflightScreenCaptureAccess(),AXIsProcessTrusted() else{
            throw Failure("桌面测试未获得屏幕录制或辅助功能授权。")
        }
        let front=Desktop.front
        var routes=[String]()
        Desktop.onRoute={path in routes.append(path);print("INPUT",path)}
        defer{Desktop.onRoute=nil}
        let p=Process(),input=Pipe(),out=Pipe()
        p.executableURL=URL(fileURLWithPath:".build/validation/WindowFixture")
        p.standardOutput=out;p.standardInput=input
        let token=UUID()
        final class Results:@unchecked Sendable{
            private let lock=NSLock()
            private var lines=""
            func add(_ str:String){lock.withLock{lines+=str}}
            var events:[String]{lock.withLock{lines.split(separator:"\n").map(String.init)}}
        }
        let results=Results()
        out.fileHandleForReading.readabilityHandler={h in
            let bytes=h.availableData
            if bytes.isEmpty {h.readabilityHandler=nil;return}
            results.add(String(decoding:bytes,as:UTF8.self))
        }
        try p.run()
        let pid=p.processIdentifier
        func frontSafe() ->Bool {p.isRunning && Desktop.front?.processIdentifier==pid}
        func waitFor(_ condition:()->Bool,_ name:String)async throws {
            for _ in 0..<120 {
                if condition(){print("PASS",name);return}
                try await Task.sleep(for:.milliseconds(25))
            }
            throw Failure("未观察到预期窗口事件 "+name+" "+results.events.joined(separator:","))
        }
        func received(_ name:String)async throws {try await waitFor({results.events.contains("FIXTURE "+name)},name)}
        func send(_ text:String){if p.isRunning{try? input.fileHandleForWriting.write(contentsOf:Data((text+"\n").utf8))}}
        defer{
            s.stop();s.practice=true
            if frontSafe(){
                front?.activate(options:[])
            }
            send("end")
            try? input.fileHandleForWriting.close()
            out.fileHandleForReading.readabilityHandler=nil
        }
        try await waitFor({frontSafe() && results.events.contains(where:{$0.hasPrefix("FIXTURE ready ")})},"separate AppKit window")
        try await Task.sleep(for:.milliseconds(320))
        let windows=(CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] ?? []).filter{($0[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value==pid}
        print("FIXTURE bounds",results.events,windows.compactMap{$0[kCGWindowBounds as String]})
        guard let area=windows.compactMap({w->CGRect? in
            guard let dict=w[kCGWindowBounds as String] as? NSDictionary else{return nil}
            return CGRect(dictionaryRepresentation:dict)
        }).first(where:{$0.width>=680 && $0.height>=440}) else{throw Failure("测试窗口不可用。")}
        s.stop();s.practice=false
        try await Task.sleep(for:.milliseconds(390))
        let frame=try await s.frame()
        try require(frame.area.contains(area),"test window visible in ScreenCaptureKit")
        guard frontSafe() else {throw Failure("测试窗口已失去焦点。")}
        let sx=CGFloat(frame.image.width)/frame.area.width,sy=CGFloat(frame.image.height)/frame.area.height
        let cut=CGRect(x:(area.minX-frame.area.minX)*sx,y:(area.minY-frame.area.minY)*sy,width:area.width*sx,height:area.height*sy)
        guard let crop=frame.image.cropping(to:cut) else {throw Failure("无法截取测试窗口。")}
        let hits=try await frame.recognize(region:CGRect(x:(area.minX-frame.area.minX)/frame.area.width,y:(frame.area.maxY-area.maxY)/frame.area.height,width:area.width/frame.area.width,height:area.height/frame.area.height))
        var owned=hits.filter{area.contains($0.rect.center)}
        print("FIXTURE label count",hits.count,owned.count)
        if !owned.contains(where:{$0.label=="蓝色起点"}) || !owned.contains(where:{$0.label=="绿色终点"}) {
            owned=try await Frame(image:crop,area:area).recognize()
            print("FIXTURE crop count",owned.count)
        }
        let start=try Hit.choose("蓝色起点",in:owned)
        let end=try Hit.choose("绿色终点",in:owned)
        try require(start.rect.minX<end.rect.minX,"Vision reads fixture from actual desktop")
        guard let button=await VisibleControls.find("检验左键",pid:pid,area:area),area.contains(button.rect.center) else{throw Failure("未定位到独立窗口按钮。")}
        try require(button.label=="检验左键","foreground accessibility match")
        let baseline=CGEvent(source:nil)!.location
        var checks=0,maxDrift:CGFloat=0
        let pointerMonitor=Task{@MainActor in
            while !Task.isCancelled {
                if let position=CGEvent(source:nil)?.location{
                    maxDrift=max(maxDrift,hypot(position.x-baseline.x,position.y-baseline.y));checks+=1
                }
                try? await Task.sleep(for:.milliseconds(6))
            }
        }
        defer{pointerMonitor.cancel();print("SYSTEM_POINTER",checks,"samples",maxDrift,"points maximum drift")}
        if CommandLine.arguments.contains("--show-guides") {
            s.marks.showInValidation=true
            defer{s.marks.showInValidation=false}
            let guide=GuideRequest(items:[
                GuideItem(shape:.arrow,target:"检验左键",caption:"点这里检查单击是否生效。",x:nil,y:nil),
                GuideItem(shape:.box,target:"提交练习",caption:"执行前会先让你确认。",x:nil,y:nil)
            ],replace:true)
            try await s.run(try guide.step(),proposed:frame,seen:owned)
            try await Task.sleep(for:.milliseconds(340))
            let marks=s.marks.windows
            let ink=marks.compactMap{$0.contentView as? Ink}
            try require(ink.count==2 && ink.allSatisfy{!$0.card.intersects(area)},"real cards outside the application")
            let screen=try await SCShareableContent.excludingDesktopWindows(true,onScreenWindowsOnly:true)
            let ids=Set(marks.map{CGWindowID($0.windowNumber)})
            let layers=screen.windows.filter{window in
                window.owningApplication?.processID==pid && window.frame.width>=680 || window.owningApplication?.processID==getpid() && ids.contains(window.windowID)
            }
            guard layers.count==3,let display=screen.displays.first(where:{$0.frame.contains(area.center)}) else{throw Failure("没有找到标注层。")}
            let filter=SCContentFilter(display:display,including:layers)
            let zone=layers.reduce(CGRect.null){$0.union($1.frame)}.insetBy(dx:-15,dy:-15).intersection(display.frame).integral
            let conf=SCStreamConfiguration()
            conf.sourceRect=zone.offsetBy(dx:-display.frame.minX,dy:-display.frame.minY)
            let backdrop=CGColor(srgbRed:0.77,green:0.84,blue:0.93,alpha:1)
            defer{withExtendedLifetime(backdrop){}}
            conf.backgroundColor=backdrop
            conf.width=Int(zone.width)*2;conf.height=Int(zone.height)*2
            conf.showsCursor=false
            let shot=try await SCScreenshotManager.captureImage(contentFilter:filter,configuration:conf)
            let png=NSBitmapImageRep(cgImage:shot).representation(using:.png,properties:[:])
            try png?.write(to:URL(fileURLWithPath:".build/validation/window-guides.png"))
            guard frontSafe() else{throw Failure("测试窗口不在前台。")}
            try await Desktop.execute(Step(.click,button.label),button.rect.center,nil,speed:1,pid:pid,interrupted:{!frontSafe()})
            try await received("left")
            try require(s.marks.windows.count==2,"mouse passed through visible guide")
            s.clear()
            send("focus");try await received("focus")
            try await Task.sleep(for:.milliseconds(240))
        }
        func run(_ step:Step,review:Bool=false,reject:Bool=false,provided:[Hit]?=nil)async throws{
            guard frontSafe() else{throw Failure("窗口焦点改变，停止测试。")}
            let f=try await s.frame()
            try require(frontSafe() && f.area.contains(area),"fixture still active")
            if step.action.targeted {
                let q=step.text.splitOnce("到")?.0 ?? step.text
                let h=try Hit.choose(q,in:provided ?? owned)
                guard area.insetBy(dx:5,dy:5).contains(h.rect.center) else{throw Failure("测试点击越界。")}
            }
            // This test build only approves hard-coded fixture input following
            // a pid, title, coordinates and focus check. No model takes part.
            let op=Task{try await s.run(step,proposed:f,seen:provided ?? owned)}
            defer{op.cancel()}
            if review || reject || s.review && step.action.mutates {
                for _ in 0..<90 {
                    if !s.pending.isEmpty {break}
                    try await Task.sleep(for:.milliseconds(18))
                }
                guard frontSafe(),!s.pending.isEmpty,s.pending.contains(step.summary) else {s.approve(false);throw Failure("没有收到预期的确认请求 "+step.summary)}
                s.approve(!reject)
                if reject {
                    try require((try? await op.value)==nil,"rejected action cancelled")
                    return
                }
            }
            try await op.value
            try await Task.sleep(for:.milliseconds(130))
        }
        try await run(Step(.type,"测试内容 42"),review:true);try await received("typed")
        try await run(Step(.key,"cmd+a"))
        try await run(Step(.type,"测试完成"),review:true);try await received("replaced")
        try await run(Step(.arrow,"蓝色起点"))
        try require(s.marks.windows.count==1,"desktop arrow overlay")
        try await run(Step(.move,"蓝色起点"))
        guard let indicator=s.marks.windows.first else{throw Failure("独立指针缺失。")}
        let here=indicator.frame.flipped.origin
        try require(hypot(here.x+9-start.rect.midX,here.y+7-start.rect.midY)<4,"virtual pointer reaches label")
        try await run(Step(.click,button.label),provided:[button]);try await received("left")
        try await run(Step(.double,"蓝色起点"),review:true);try await received("double")
        try await run(Step(.right,"绿色终点"),review:true);try await received("right")
        try await run(Step(.drag,"蓝色起点到绿色终点"),review:true);try await received("drag")
        let middle=frame.area.center
        guard area.contains(middle),middle.y>area.maxY-275,middle.y<area.maxY-115 else {throw Failure("屏幕中心不在测试窗口滚动区域。")}
        for direction in ["down","up","left","right"]{
            try await run(Step(.scroll,direction))
            try await received(["left","right"].contains(direction) ? direction+"Scroll":direction)
        }
        guard let review=await VisibleControls.find("提交练习",pid:pid,area:area) else{throw Failure("未定位到确认按钮。")}
        try await run(Step(.click,review.label),reject:true,provided:[review])
        try require(!results.events.contains("FIXTURE reviewed"),"no click on rejected action")
        try await run(Step(.click,review.label),review:true,provided:[review]);try await received("reviewed")
        try require(s.capture.sequence>=3,"continuous display updates")
        try require(routes.contains("AX.click"),"native AXPress")
        try require(checks>100 && maxDrift<1,"system pointer stayed in place")
        print("DESKTOP OK",token.uuidString.prefix(6),s.capture.sequence,"frames")
    }
}
