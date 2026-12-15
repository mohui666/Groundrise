import AppKit
import QuartzCore

struct GuideItem:Codable,Equatable {
    var shape:Verb
    var target:String
    var caption:String
    var x:Int?
    var y:Int?
    var safe:Bool {
        guard [.arrow,.circle,.box,.note].contains(shape),caption.count<=180,target.count<=120,
              (x==nil)==(y==nil),[x,y].compactMap({$0}).allSatisfy({(0...1000).contains($0)}) else{return false}
        return shape == .note ? !caption.trim.isEmpty : (!target.trim.isEmpty || x != nil)
    }
}
struct GuideRequest:Codable {
    var items:[GuideItem]
    var replace:Bool
    func step()throws->Step{
        if items.isEmpty && replace{return Step(.clear)}
        guard !items.isEmpty,items.count<=6,items.allSatisfy({$0.safe}) else{throw Failure("标注内容不完整，未显示。")}
        var result=Step(.guide)
        result.items=items;result.replace=replace
        return result
    }
    static var schema:Packet {
        let axis:Packet=["type":["integer","null"]]
        let fields:Packet=["shape":["type":"string","enum":["arrow","circle","box","note"]] as Packet,
                           "target":["type":"string","description":"Exact visible text, or short name of icon."],
                           "caption":["type":"string","description":"Brief, specific instruction or explanation next to this target, in the user's language. Limit 45 characters."],
                           "x":axis,"y":axis]
        let one:Packet=["type":"object","properties":fields,"required":["shape","target","caption","x","y"],"additionalProperties":false]
        return ["type":"array","items":one]
    }
    static var tool:Packet{
        let properties:Packet=["items":schema,"replace":["type":"boolean","description":"Replace existing annotations unless user asks to add."]]
        let params:Packet=["type":"object","properties":properties,"required":["items","replace"],"additionalProperties":false]
        return ["type":"function","name":"screen_guide","description":"Display 1–6 click-through arrows, rings, boxes or floating notes in one operation. Always use for guidance, teaching, or explaining UI elements. Target center x,y in 0–1000 relative to the last image. Give each target its own concise helpful caption; only mark things currently visible. Never clicks or types.","parameters":params]
    }
}

struct GuideLayout {
    let target:CGRect
    let card:CGRect
    let union:CGRect
    let start:CGPoint
    let control:CGPoint
    let tip:CGPoint
    static func fit(_ rect:CGRect,inside area:CGRect)->CGRect{
        let w=min(rect.width,area.width),h=min(rect.height,area.height)
        return CGRect(x:min(max(rect.minX,area.minX),area.maxX-w),y:min(max(rect.minY,area.minY),area.maxY-h),width:w,height:h)
    }
    // Coordinates are in global display points, with Y increasing downwards.
    // The label and the leader use separate obstacle sets: the leader can
    // enter a window, but a card should stay outside it whenever space allows.
    static func layout(for target:CGRect,size:CGSize,area:CGRect,avoid:[CGRect],texts:[CGRect]=[],outside:CGRect?=nil,exclusions:[CGRect]=[])->GuideLayout{
        let screen=area.insetBy(dx:10,dy:10)
        let t=fit(target.insetBy(dx:-7,dy:-6),inside:area.insetBy(dx:3,dy:3))
        let w=size.width,h=size.height
        let margin:CGFloat=46
        let x=t.midX-w/2,y=t.midY-h/2
        let protected=avoid.filter{!$0.isEmpty}
        let lines=(protected+texts+exclusions).filter{r in !r.contains(t.center) && !r.isEmpty}
        let important=protected+[t]
        var options=[CGRect]()
        var known=Set<String>()
        func add(_ x:CGFloat,_ y:CGFloat){
            let r=fit(CGRect(x:x.rounded(),y:y.rounded(),width:w,height:h),inside:screen)
            let key="\(Int(r.minX)):\(Int(r.minY))"
            if !known.contains(key){known.insert(key);options.append(r)}
        }
        func around(_ region:CGRect,gap:CGFloat) {
            for dy:CGFloat in [-22,20,-h-44,h+44,-2*h-52,2*h+52,0] {
                add(region.maxX+gap,y+dy)
                add(region.minX-w-gap,y+dy)
            }
            for dx:CGFloat in [-20,20,-w/2,w/2,-w-36,w+36,0]{
                add(x+dx,region.maxY+gap)
                add(x+dx,region.minY-h-gap)
            }
        }
        around(t,gap:margin)
        if t.width>2*t.height {
            // Wide headings often leave open space near either end.
            for left in [t.minX,t.midX-w/2,t.maxX-w,screen.minX,screen.maxX-w] {
                add(left,t.minY-h-margin)
                add(left,t.maxY+margin)
            }
        }
        if let outside {around(outside,gap:24)}
        for obstacle in protected.prefix(24) where obstacle.insetBy(dx:-w,dy:-h).intersects(t){
            for dy:CGFloat in [0,-h-22,h+22] {
                add(obstacle.maxX+20,y+dy)
                add(obstacle.minX-w-20,y+dy)
            }
        }
        // Dense toolbars and targets near the screen edge need an escape route
        // to the nearest blank portion of the display.
        for top in stride(from:screen.minY,through:screen.maxY,by:max(32,h*0.72)){
            add(screen.minX+5,top);add(screen.maxX-w-5,top)
        }
        for left in stride(from:screen.minX,through:screen.maxX,by:max(70,w*0.58)){
            add(left,screen.minY+8);add(left,screen.maxY-h-8)
        }
        func edge(_ r:CGRect,_ pt:CGPoint)->CGPoint{
            let dx=pt.x-r.midX,dy=pt.y-r.midY
            let d=max(1,abs(dx)/max(1,r.width*0.5),abs(dy)/max(1,r.height*0.5))
            return CGPoint(x:r.midX+dx/d,y:r.midY+dy/d)
        }
        func score(_ b:CGRect)->CGFloat{
            let padded=b.insetBy(dx:-12,dy:-12)
            let dx=max(0,t.minX-b.maxX,b.minX-t.maxX)
            let dy=max(0,t.minY-b.maxY,b.minY-t.maxY)
            var penalty=hypot(dx,dy)+0.06*hypot(t.midX-b.midX,t.midY-b.midY)
            if b.insetBy(dx:-21,dy:-21).intersects(t){penalty+=10_000_000}
            for other in important {
                let overlap=padded.intersection(other)
                if !overlap.isNull {penalty+=100_000+overlap.width*overlap.height}
            }
            for other in texts where padded.intersects(other) {penalty+=2400}
            if let outside,padded.intersects(outside){penalty+=1100}
            if b.minX>t.maxX || b.maxX<t.minX {penalty-=min(68,0.3*w)}
            if abs(b.midY-t.midY)>=12 && abs(b.midY-t.midY)<36 {penalty-=20}
            return penalty
        }
        let candidates=options.map{($0,score($0))}.sorted{$0.1<$1.1}
        var best=CGFloat.greatestFiniteMagnitude
        var box=options[0],start=CGPoint.zero,tip=CGPoint.zero,control=CGPoint.zero
        for (b,cost) in candidates.prefix(55) {
            if cost>=best{break}
            let inset=min(t.width/2,18)
            let near=min(t.maxX-inset,max(t.minX+inset,b.midX))
            var ends=[edge(t,edge(b,t.center))]
            if t.width>2*t.height && (b.maxY<t.minY || b.minY>t.maxY) {
                for x in [near,t.minX+inset,t.maxX-inset]{
                    ends.append(CGPoint(x:x,y:b.maxY<t.minY ? t.minY:t.maxY))
                }
            }
            for e in ends {
            let a=edge(b,e)
            for bend:CGFloat in [0.15,-0.15,0,0.3,-0.3,0.48,-0.48]{
                let dx=e.x-a.x,dy=e.y-a.y
                let knee=CGPoint(x:min(screen.maxX,max(screen.minX,a.x+dx*0.5-dy*bend)),y:min(screen.maxY,max(screen.minY,a.y+dy*0.5+dx*bend)))
                var penalty=cost+0.68*hypot(dx,dy)+(bend==0 ? 8:abs(bend)*20)
                let region=CGRect(origin:a,size:CGSize(width:1,height:1)).union(CGRect(origin:knee,size:CGSize(width:1,height:1))).union(CGRect(origin:e,size:CGSize(width:1,height:1))).insetBy(dx:-6,dy:-6)
                let blockers=lines.filter{$0.intersects(region)}.map{$0.insetBy(dx:-4,dy:-4)}
                for j in 1..<25{
                    let f=CGFloat(j)/25,u=1-f
                    let p=CGPoint(x:u*u*u*a.x+3*f*u*knee.x+f*f*f*e.x,y:u*u*u*a.y+3*f*u*knee.y+f*f*f*e.y)
                    if blockers.contains(where:{$0.contains(p)}) || t.contains(p) || b.insetBy(dx:2,dy:2).contains(p) {penalty+=420}
                    if penalty>=best{break}
                }
                if penalty<best {best=penalty;box=b;start=a;control=knee;tip=e}
            }
            }
        }
        let bounds=box.union(t).union(CGRect(origin:control,size:.init(width:1,height:1))).insetBy(dx:-16,dy:-16)
        return GuideLayout(target:t,card:box,union:bounds,start:start,control:control,tip:tip)
    }

}

@MainActor final class Ink:NSView {
    override var isFlipped:Bool{true}
    var verb=Verb.circle
    var text="",caption=""
    var fg=NSColor.white,bg=NSColor(hex:0x1d263c)
    var accent=NSColor(hex:0x1976ff)
    var layout:GuideLayout?
    var order:Int?
    var proof:TargetProof?
    var owner:WindowBinding?
    var card:CGRect {layout?.card ?? .zero}
    private func local(_ p:CGPoint)->CGPoint {
        CGPoint(x:p.x-(layout?.union.minX ?? 0),y:p.y-(layout?.union.minY ?? 0))
    }
    private func local(_ r:CGRect)->CGRect{CGRect(origin:local(r.origin),size:r.size)}
    private func stroke(_ p:NSBezierPath,width:CGFloat){
        p.lineCapStyle = .round;p.lineJoinStyle = .round
        NSColor.white.withAlphaComponent(0.93).setStroke();p.lineWidth=width+3;p.stroke()
        accent.setStroke();p.lineWidth=width;p.stroke()
    }
    static func paragraph()->NSMutableParagraphStyle {
        let p=NSMutableParagraphStyle()
        p.lineSpacing=2
        p.lineBreakMode = .byWordWrapping
        return p
    }
    static func captionFont(_ text:String)->NSFont{
        text.isEmpty ? .systemFont(ofSize:15,weight:.medium):.systemFont(ofSize:13)
    }
    static func measure(_ text:String,caption:String,numbered:Bool)->CGSize{
        let pad:CGFloat=numbered ? 54:28
        let title=(text as NSString).size(withAttributes:[.font:NSFont.systemFont(ofSize:14,weight:.semibold)]).width
        if caption.isEmpty{return CGSize(width:min(280,max(58,ceil(title)+pad)),height:36)}
        let f=captionFont(text)
        let line=(caption as NSString).size(withAttributes:[.font:f]).width
        let width=min(248,max(122,title,min(232,line+4)))
        let measured=(caption as NSString).boundingRect(with:CGSize(width:width,height:340),options:[.usesLineFragmentOrigin,.usesFontLeading],attributes:[.font:f,.paragraphStyle:paragraph()])
        return CGSize(width:ceil(width)+pad,height:ceil(measured.height)+(text.isEmpty ? 22:44))
    }
    override func draw(_ dirtyRect:NSRect) {
        if verb == .move {
            let r=CGRect(x:0,y:0,width:37,height:37)
            NSGradient(colors:[accent.withAlphaComponent(0.66),accent.withAlphaComponent(0.02)])?.draw(in:NSBezierPath(ovalIn:r),relativeCenterPosition:.zero)
            let p=NSBezierPath()
            p.move(to:CGPoint(x:9,y:7))
            for q in [CGPoint(x:29,y:19),CGPoint(x:20,y:21),CGPoint(x:16,y:30)]{p.line(to:q)}
            p.close();NSColor.white.setStroke();p.lineWidth=3.2;p.lineJoinStyle = .round;p.stroke();accent.setFill();p.fill()
            return
        }
        guard let layout else{return}
        let t=local(layout.target),b=local(layout.card)
        if verb != .note {
            let p=verb == .circle ? NSBezierPath(ovalIn:t.insetBy(dx:-t.width*0.13,dy:-t.height*0.15)):NSBezierPath(roundedRect:t,xRadius:9,yRadius:9)
            if verb != .arrow {stroke(p,width:2.7)}
            let start=local(layout.start),tip=local(layout.tip),knee=local(layout.control)
            let a=NSBezierPath()
            a.move(to:start)
            a.curve(to:tip,controlPoint1:knee,controlPoint2:knee)
            let angle=atan2(tip.y-knee.y,tip.x-knee.x)
            for k in [-0.55,0.55]{a.move(to:tip);a.line(to:CGPoint(x:tip.x-10*cos(angle+k),y:tip.y-10*sin(angle+k)))}
            stroke(a,width:2.8)
        }
        NSGraphicsContext.saveGraphicsState()
        let shadow=NSShadow();shadow.shadowColor=NSColor.black.withAlphaComponent(0.24);shadow.shadowBlurRadius=9;shadow.shadowOffset=CGSize(width:0,height:-2);shadow.set()
        fill(b,bg.withAlphaComponent(0.97),13)
        NSGraphicsContext.restoreGraphicsState()
        let rim=NSBezierPath(roundedRect:b,xRadius:13,yRadius:13)
        NSColor.white.withAlphaComponent(0.34).setStroke();rim.lineWidth=0.8;rim.stroke()
        var left=b.minX+14
        if let order {
            let dot=CGRect(x:b.minX+9,y:b.minY+8,width:20,height:20)
            fill(dot,accent,10);label(String(order),dot,12,.white,.bold,center:true)
            left+=25
        }
        if !text.isEmpty{
            label(text,CGRect(x:left,y:b.minY+6,width:b.maxX-left-12,height:24),14,fg,.semibold)
        }
        if !caption.isEmpty {
            let y=b.minY+(text.isEmpty ? 10:31)
            let zone=CGRect(x:left,y:y,width:b.maxX-left-12,height:b.maxY-y-6)
            (caption as NSString).draw(with:zone,options:[.usesLineFragmentOrigin,.usesFontLeading,.truncatesLastVisibleLine],attributes:[.font:Self.captionFont(text),.foregroundColor:fg.withAlphaComponent(0.94),.paragraphStyle:Self.paragraph()])
        }
    }
}

@MainActor final class PointerHalo:NSView {
    var pressed=false {didSet{needsDisplay=true}}
    override func draw(_ dirtyRect:NSRect){
        let circle=NSBezierPath(ovalIn:bounds.insetBy(dx:pressed ? 11:6,dy:pressed ? 11:6))
        let blue=NSColor(hex:0x1a90ff)
        blue.withAlphaComponent(pressed ? 0.25:0.08).setFill();circle.fill()
        NSColor.white.withAlphaComponent(0.91).setStroke();circle.lineWidth=4;circle.stroke()
        blue.setStroke();circle.lineWidth=2.3;circle.stroke()
    }
}

@MainActor final class Marks:NSObject {
    var windows=[NSPanel]()
    var cursor:NSPanel?,closeButton:NSPanel?,hovered:NSPanel?
    var foreground=NSColor.white,background=NSColor(hex:0x1d263c),accent=NSColor(hex:0x1976ff)
    weak var panel:NSPanel?
    var changed:((Bool)->Void)?
    #if GR_VALIDATION
    var showInValidation=false
    #endif
    private var displayOverlays:Bool {
        #if GR_VALIDATION
        if showInValidation {return true}
        #endif
        return !CommandLine.arguments.contains("--self-test")
    }
    func clear(){closeButton?.orderOut(nil);hovered=nil;windows.forEach{$0.orderOut(nil)};windows=[];hidePointer();changed?(false)}
    func hidePointer(){cursor?.orderOut(nil);cursor=nil}
    private func make(_ verb:Verb,_ r:CGRect,_ text:String="",caption:String="",layout:GuideLayout?=nil,order:Int?=nil,owner:WindowBinding?=nil)->NSPanel {
        let p=NSPanel(contentRect:r.flipped,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        p.isOpaque=false;p.backgroundColor = .clear;p.hasShadow=false;p.hidesOnDeactivate=false;p.ignoresMouseEvents=true;p.level = .statusBar
        p.collectionBehavior=[.fullScreenAuxiliary,.ignoresCycle]
        let view=Ink(frame:CGRect(origin:.zero,size:r.size));view.verb=verb;view.text=text;view.caption=caption;view.layout=layout;view.order=order;view.fg=foreground;view.bg=background;view.accent=accent
        view.owner=owner
        p.contentView=view
        if displayOverlays && (owner?.inFront ?? true) {
            if verb != .move && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                p.alphaValue=0;p.orderFrontRegardless()
                NSAnimationContext.runAnimationGroup{$0.duration=0.12;p.animator().alphaValue=1}
            } else {p.orderFrontRegardless()}
        }
        return p
    }
    func pinPointer(_ point:CGPoint) {
        let r=CGRect(x:point.x-9,y:point.y-7,width:37,height:37)
        windows.append(make(.move,r));changed?(true)
    }
    func pointer(_ point:CGPoint) {
        let r=CGRect(x:point.x-9,y:point.y-7,width:37,height:37)
        if let cursor {cursor.setFrameOrigin(r.flipped.origin)} else {cursor=make(.move,r)}
    }
    func halo(at point:CGPoint,pressed:Bool){
        let rect=CGRect(x:point.x-23,y:point.y-23,width:46,height:46)
        if !(cursor?.contentView is PointerHalo) {
            hidePointer()
            let window=make(.move,rect)
            window.contentView=PointerHalo(frame:CGRect(origin:.zero,size:rect.size))
            cursor=window
        }
        cursor?.setFrameOrigin(rect.flipped.origin)
        (cursor?.contentView as? PointerHalo)?.pressed=pressed
    }
    func mark(_ verb:Verb,_ rect:CGRect,_ text:String="",caption:String="",order:Int?=nil,avoiding:[CGRect]=[],proof:TargetProof?=nil,context:GuideContext=GuideContext()) {
        let screen=NSScreen.screens.first{$0.frame.flipped.contains(rect.center)} ?? NSScreen.main
        guard let screen else{return}
        // Leave long text in the document and keep only the explanation in the card.
        let omitTitle=verb == .note || (!caption.trim.isEmpty && (text.count>22 || caption.token==text.token))
        let title=omitTitle ? "" : (text.isEmpty ? "这里":String(text.prefix(40)))
        let subtitle=verb == .note ? String(text.prefix(200)) : String(caption.prefix(180))
        let size=Ink.measure(title,caption:subtitle,numbered:order != nil)
        let visible=screen.visibleFrame.flipped.union(rect).intersection(screen.frame.flipped)
        let area=context.owner.map{visible.intersection($0.bounds)} ?? visible
        guard !area.isEmpty else{return}
        let cards=windows.compactMap{($0.contentView as? Ink)?.card}
        let existing=windows.compactMap{($0.contentView as? Ink)?.layout?.target}
        let avoid=cards+existing+avoiding+context.controls+[panel?.frame.flipped ?? .zero]
        let layout=GuideLayout.layout(for:rect,size:size,area:area,avoid:avoid,texts:context.texts,outside:context.owner == nil ? context.window:nil,exclusions:context.exclusions)
        if windows.count>=12 {windows.removeFirst().orderOut(nil)}
        let window=make(verb,layout.union,title,caption:subtitle,layout:layout,order:order,owner:context.owner)
        (window.contentView as? Ink)?.proof=proof
        windows.append(window)
        changed?(true)
    }
    var nextNumber:Int{(windows.compactMap{($0.contentView as? Ink)?.order}.max() ?? 0)+1}
    func reference(_ query:String)throws->TargetProof? {
        let cards=windows.compactMap{$0.contentView as? Ink}.filter{$0.order != nil}
        guard !cards.isEmpty else{return nil}
        let numbers=["一","二","三","四","五","六","七","八","九","十","十一","十二"]
        for index in 1...12 {
            let forms=[String(index),numbers[index-1]]
            if forms.contains(where:{["第"+$0+"个","第"+$0+"处",$0+"号","第"+$0+"项","第"+$0+"个标注"].contains(query.token)}) {
                guard let p=cards.first(where:{$0.order==index})?.proof else {throw Failure("这个编号没有可操作的目标。")}
                return p
            }
        }
        return nil
    }
    func style(_ arg:String) {
        let colors=["黑":0x191922,"白":0xffffff,"蓝":0x1465de,"红":0xda3349,"绿":0x04795c,"紫":0x6945d2,"黄":0xffdf71,"橙":0xf97723,"粉":0xfb91c3]
        for (k,c) in colors where arg.contains(k) {
            if arg.contains("背景"){
                background=NSColor(hex:c)
                foreground=background.brightnessComponent>0.88 && background.saturationComponent<0.8 ? .black:.white
            } else if arg.contains("箭头") || arg.contains("圈") || arg.contains("线") {accent=NSColor(hex:c)}
            else{foreground=NSColor(hex:c)}
        }
        for w in windows {if let v=w.contentView as? Ink {v.fg=foreground;v.bg=background;v.accent=accent;v.needsDisplay=true}}
    }
    @objc func removeHovered(){
        guard let current=hovered else{return}
        current.orderOut(nil);windows.removeAll{$0===current};closeButton?.orderOut(nil);hovered=nil;changed?(!windows.isEmpty)
    }
    /// Never leave a guide on a different application or Space. A bound
    /// window can continue receiving independent input while its ink is hidden.
    func syncVisibility() {
        guard displayOverlays,!windows.isEmpty else{return}
        var visible=[CGWindowID:Bool]()
        for window in windows {
            guard let owner=(window.contentView as? Ink)?.owner else{continue}
            if visible[owner.id]==nil {visible[owner.id]=owner.valid() && owner.inFront}
            if visible[owner.id]==true {
                if !window.isVisible{window.orderFrontRegardless()}
            }else if window.isVisible{
                window.orderOut(nil)
                if hovered===window {closeButton?.orderOut(nil);hovered=nil}
            }
        }
    }
    func checkHover(){
        syncVisibility()
        guard !windows.isEmpty else{return}
        let mouse=NSEvent.mouseLocation
        if closeButton?.isVisible==true && closeButton?.frame.contains(mouse)==true {return}
        guard let w=windows.last(where:{
            guard $0.isVisible,let v=$0.contentView as? Ink,let l=v.layout else{return false}
            return l.card.flipped.insetBy(dx:-10,dy:-10).contains(mouse) || l.target.flipped.insetBy(dx:-4,dy:-4).contains(mouse)
        }),let ink=w.contentView as? Ink else {
            closeButton?.orderOut(nil);hovered=nil;return
        }
        if hovered===w {return}
        hovered=w
        if closeButton==nil {
            let p=NSPanel(contentRect:CGRect(x:0,y:0,width:22,height:22),styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
            p.backgroundColor = .clear;p.isOpaque=false;p.level = .popUpMenu;p.hidesOnDeactivate=false;p.collectionBehavior=[.fullScreenAuxiliary]
            let button=NSButton(image:NSImage(systemSymbolName:"xmark.circle.fill",accessibilityDescription:"删除标注")!,target:self,action:#selector(removeHovered))
            button.isBordered=false;button.imageScaling = .scaleProportionallyUpOrDown;button.contentTintColor = .labelColor
            p.contentView=button;closeButton=p
        }
        let card=ink.card.flipped
        closeButton?.setFrameOrigin(CGPoint(x:card.minX-8,y:card.maxY-15));closeButton?.orderFrontRegardless()
    }
}

struct GuideContext {
    var owner:WindowBinding?
    var window:CGRect?
    var controls:[CGRect]=[]
    var texts:[CGRect]=[]
    var exclusions:[CGRect]=[]
    func bounds(for hit:Hit)->CGRect {
        let r=hit.rect
        if let control=controls.filter({$0.contains(r.center) && $0.width<420 && $0.height<100}).min(by:{$0.width*$0.height<$1.width*$1.height}) {return control}
        if let nearby=texts.filter({$0.insetBy(dx:-7,dy:-5).contains(r.center)}).min(by:{$0.width<$1.width}){
            return nearby.union(r)
        }
        if hit.inferred && hit.label.count>1 {
            let w=min(144,max(40,CGFloat(hit.label.count)*15))
            return CGRect(x:r.midX-w/2,y:r.midY-13,width:w,height:26)
        }
        return r
    }
    @MainActor static func make(_ frame:Frame,hits:[Hit],practice:Bool,album:Album,panel:NSPanel?,pid:pid_t,binding:WindowBinding?=nil)->GuideContext {
        var c=GuideContext()
        c.texts=hits.map{$0.rect}
        if practice {
            c.window=panel?.frame.flipped
            c.controls=album.buttons.map{$0.offsetBy(dx:frame.area.minX,dy:frame.area.minY)}
            let footer=CGRect(x:frame.area.minX,y:frame.area.maxY+7,width:frame.area.width,height:46)
            c.exclusions=[footer]
        } else if let binding {
            c.owner=binding
            c.window=binding.bounds
        } else if let info=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]]{
            for w in info where (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value==pid {
                if let d=w[kCGWindowBounds as String] as? NSDictionary,let r=CGRect(dictionaryRepresentation:d),r.width>120,r.height>100,r.intersects(frame.area){
                    c.window=r;break
                }
            }
        }
        return c
    }
}
