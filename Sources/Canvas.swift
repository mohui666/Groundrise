import SwiftUI
import AppKit

extension NSColor {
    convenience init(hex:Int) {self.init(srgbRed:CGFloat(hex>>16)/255,green:CGFloat(hex>>8 & 255)/255,blue:CGFloat(hex & 255)/255,alpha:1)}
}
func fill(_ rect:CGRect,_ color:NSColor,_ r:CGFloat=0) {
    color.setFill(); NSBezierPath(roundedRect:rect,xRadius:r,yRadius:r).fill()
}
func label(_ s:String,_ rect:CGRect,_ size:CGFloat,_ color:NSColor,_ weight:NSFont.Weight = .medium,center:Bool=false) {
    let p=NSMutableParagraphStyle(); p.alignment=center ? .center : .left; p.lineBreakMode = .byTruncatingTail
    let f=NSFont.systemFont(ofSize:size,weight:weight)
    let attrs:[NSAttributedString.Key:Any]=[.font:f,.foregroundColor:color,.paragraphStyle:p]
    let h=(s as NSString).size(withAttributes:attrs).height
    (s as NSString).draw(in:CGRect(x:rect.minX,y:rect.midY-h/2,width:rect.width,height:h+1),withAttributes:attrs)
}
func polygon(_ points:[CGPoint],_ color:NSColor) {
    let p=NSBezierPath(); p.move(to:points[0]); for point in points.dropFirst(){p.line(to:point)};p.close();color.setFill();p.fill()
}

@MainActor final class Album:NSView {
    override var isFlipped:Bool { true }
    var index=0
    var favorites=Set<Int>()
    var names=["暮色山湖","海上初阳","极夜雪峰"]
    var changed:(()->Void)?
    var favorite:Bool { favorites.contains(index) }
    let buttons=[CGRect(x:221,y:123,width:72,height:32),CGRect(x:302,y:123,width:72,height:32),CGRect(x:383,y:123,width:86,height:32)]
    init(){super.init(frame:CGRect(x:0,y:0,width:482,height:168))}
    required init?(coder:NSCoder){fatalError()}
    override func draw(_ dirtyRect:NSRect) {
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect:bounds,xRadius:15,yRadius:15).addClip()
        fill(bounds,NSColor(hex:0xF0F2F8))
        let t=[(0x7069c0,0xffaf85,0x3c487e,0x1e234d),(0x349fb5,0xffdd9b,0x317c91,0x134658),(0x252256,0xa1dfdc,0x505e93,0x20254c)][index]
        NSGradient(colors:[NSColor(hex:t.0),NSColor(hex:t.1)])!.draw(in:CGRect(x:0,y:0,width:482,height:111),angle:90)
        let sun=CGFloat([324,155,377][index])
        for i in (1...5).reversed(){let r=CGFloat(15+i*5);fill(CGRect(x:sun-r,y:52-r,width:r*2,height:r*2),NSColor.white.withAlphaComponent(0.05),r)}
        fill(CGRect(x:sun-17,y:35,width:34,height:34),NSColor(hex:0xfff0cb),17)
        for i in 0..<3 {
            var pts=[CGPoint(x:0,y:83)]
            for j in 0...48 {
                let x=CGFloat(j)*10.1
                let n=sin(x/28+CGFloat(index*2+i))+0.42*cos(x/12+CGFloat(i))+0.12*sin(x/3)
                let y=58+CGFloat(i)*9 + n*8 - abs(x-sun)*0.06
                pts.append(CGPoint(x:x,y:y))
            }
            pts.append(CGPoint(x:482,y:83))
            polygon(pts,NSColor(hex:t.2).withAlphaComponent(0.28+CGFloat(i)*0.26))
        }
        NSGradient(colors:[NSColor(hex:t.1),NSColor(hex:t.2)])!.draw(in:CGRect(x:0,y:81,width:482,height:30),angle:90)
        for i in 0..<14 {let w=CGFloat((i*31)%38+3);fill(CGRect(x:sun+sin(CGFloat(i)*4)*12-w/2,y:82+CGFloat(i)*1.9,width:w,height:0.85),NSColor.white.withAlphaComponent(0.55))}
        for side in [0,1] {
            func point(_ x:CGFloat,_ y:CGFloat)->CGPoint{CGPoint(x:side==0 ? x : 482-x,y:y)}
            let width:CGFloat=side==0 ? 180 : 96
            polygon([point(0,58),point(width,104),point(width+96,111),point(0,111)],NSColor(hex:t.3))
            for j in 0..<50 {let x=CGFloat(j)*width/50; let y=59+46*x/width; let h=(1-x/width)*CGFloat(8+(j*19)%26); polygon([point(x-0.18*h,y+3),point(x,y-h),point(x+0.18*h,y+3)],NSColor(hex:t.3))}
        }
        fill(CGRect(x:14,y:13,width:60,height:23),NSColor.black.withAlphaComponent(0.28),11.5)
        label("0\(index+1)  /  03",CGRect(x:14,y:13,width:60,height:23),11,.white,.semibold,center:true)
        label(names[index],CGRect(x:16,y:112,width:194,height:54),17,NSColor(hex:0x212539),.semibold)
        for (i,rect) in buttons.enumerated(){
            fill(rect,i==2 ? NSColor(hex:favorite ? 0xca4269 : 0x5351d6) : .white,10)
            label(["上一张","下一张",favorite ? "取消收藏" : "收藏"][i],rect,14,i==2 ? .white : NSColor(hex:0x32364a),.semibold,center:true)
        }
        NSGraphicsContext.restoreGraphicsState()
    }
    func capture() throws -> Frame {
        guard let w=window,let rep=bitmapImageRepForCachingDisplay(in:bounds) else {throw Failure("练习画面尚未就绪。")}
        cacheDisplay(in:bounds,to:rep)
        guard let image=rep.cgImage else {throw Failure("练习画面不可用。")}
        return Frame(image:image,area:w.convertToScreen(convert(bounds,to:nil)).flipped)
    }
    override func mouseUp(with event:NSEvent) {try? tap(convert(event.locationInWindow,from:nil))}
    func tap(_ point:CGPoint) throws {
        guard let i=buttons.firstIndex(where:{$0.contains(point)}) else {throw Failure("这里没有可操作的按钮。")}
        if i==2 {if favorite {favorites.remove(index)} else {favorites.insert(index)}} else {index=(index+(i==0 ? 2 : 1))%3}
        needsDisplay=true; changed?()
    }
}
struct AlbumView:NSViewRepresentable {
    let album:Album
    func makeNSView(context:Context)->Album {album}
    func updateNSView(_ nsView:Album,context:Context){}
}

@MainActor final class Ink:NSView {
    var verb=Verb.circle
    var text=""
    var fg=NSColor.white, bg=NSColor(hex:0x4338ca)
    override func draw(_ dirtyRect:NSRect) {
        let r=bounds.insetBy(dx:6,dy:6)
        if verb == .note {
            fill(r,bg,12)
            let p=NSMutableParagraphStyle();p.lineBreakMode = .byWordWrapping
            (text as NSString).draw(in:r.insetBy(dx:13,dy:9),withAttributes:[.font:NSFont.systemFont(ofSize:15,weight:.semibold),.foregroundColor:fg,.paragraphStyle:p])
            return
        }
        if verb == .move {
            let p=NSBezierPath();p.move(to:CGPoint(x:3,y:35))
            for q in [CGPoint(x:27,y:20),CGPoint(x:17,y:17),CGPoint(x:12,y:6)] {p.line(to:q)}
            p.close();NSColor.white.setStroke();p.lineWidth=4;p.stroke();bg.setFill();p.fill();return
        }
        let p:NSBezierPath
        if verb == .arrow {
            p=NSBezierPath(); p.move(to:CGPoint(x:7,y:44));p.curve(to:CGPoint(x:83,y:7),controlPoint1:CGPoint(x:50,y:45),controlPoint2:CGPoint(x:78,y:34))
            p.move(to:CGPoint(x:66,y:17));p.line(to:CGPoint(x:83,y:7));p.line(to:CGPoint(x:89,y:27))
        } else {p=verb == .box ? NSBezierPath(roundedRect:r,xRadius:9,yRadius:9) : NSBezierPath(ovalIn:r)}
        p.lineCapStyle = .round;p.lineJoinStyle = .round
        NSColor.white.setStroke();p.lineWidth=6;p.stroke();bg.setStroke();p.lineWidth=3.5;p.stroke()
    }
}
@MainActor final class Marks {
    var windows=[NSPanel]()
    var cursor:NSPanel?,closeButton:NSPanel?,hovered:NSPanel?
    var foreground=NSColor.white,background=NSColor(hex:0x5141de)
    func clear(){closeButton?.orderOut(nil);hovered=nil;windows.forEach{$0.orderOut(nil)};windows=[];hidePointer()}
    func hidePointer(){cursor?.orderOut(nil);cursor=nil}
    private func make(_ verb:Verb,_ r:CGRect,_ text:String="")->NSPanel {
        let p=NSPanel(contentRect:r.flipped,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        p.isOpaque=false;p.backgroundColor = .clear;p.hasShadow=false;p.hidesOnDeactivate=false;p.ignoresMouseEvents=true;p.level = .statusBar
        p.collectionBehavior=[.canJoinAllSpaces,.fullScreenAuxiliary,.ignoresCycle]
        let view=Ink(frame:CGRect(origin:.zero,size:r.size));view.verb=verb;view.text=text;view.fg=foreground;view.bg=background
        p.contentView=view;p.orderFrontRegardless();return p
    }
    func pointer(_ point:CGPoint) {
        let r=CGRect(x:point.x-3,y:point.y-3,width:34,height:38)
        if let cursor {cursor.setFrameOrigin(r.flipped.origin)} else {cursor=make(.move,r)}
    }
    func mark(_ verb:Verb,_ rect:CGRect,_ text:String="") {
        var r=rect.insetBy(dx:-16,dy:-12)
        if verb == .arrow {r=CGRect(x:rect.midX-83,y:rect.minY-50,width:98,height:52)}
        if verb == .note {r=rect}
        if windows.count>=12 {windows.removeFirst().orderOut(nil)}
        windows.append(make(verb,r,text))
    }
    func style(_ arg:String) {
        let colors=["黑":0x191922,"白":0xffffff,"蓝":0x1465de,"红":0xda3349,"绿":0x04795c,"紫":0x6945d2,"黄":0xffdf71,"橙":0xf97723,"粉":0xfb91c3]
        for (k,c) in colors where arg.contains(k) {
            if arg.contains("背景"){background=NSColor(hex:c)}else{foreground=NSColor(hex:c)}
        }
        for w in windows {if let v=w.contentView as? Ink {v.fg=foreground;v.bg=background;v.needsDisplay=true}}
    }
}

extension Marks {
    @objc func removeHovered(){
        guard let current=hovered else{return}
        current.orderOut(nil);windows.removeAll{$0===current};closeButton?.orderOut(nil);hovered=nil
    }
    func checkHover(){
        let mouse=NSEvent.mouseLocation
        if closeButton?.isVisible==true && closeButton?.frame.contains(mouse)==true {return}
        guard let w=windows.last(where:{$0.frame.insetBy(dx:-6,dy:-6).contains(mouse)}) else {
            closeButton?.orderOut(nil);hovered=nil;return
        }
        if hovered===w {return}
        hovered=w
        if closeButton==nil {
            let p=NSPanel(contentRect:CGRect(x:0,y:0,width:22,height:22),styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
            p.backgroundColor = .clear;p.isOpaque=false;p.level = .popUpMenu;p.hidesOnDeactivate=false;p.collectionBehavior=[.canJoinAllSpaces,.fullScreenAuxiliary]
            let button=NSButton(image:NSImage(systemSymbolName:"xmark.circle.fill",accessibilityDescription:"删除标注")!,target:self,action:#selector(removeHovered))
            button.isBordered=false;button.imageScaling = .scaleProportionallyUpOrDown;button.contentTintColor = .labelColor
            p.contentView=button;closeButton=p
        }
        closeButton?.setFrameOrigin(CGPoint(x:w.frame.minX-6,y:w.frame.maxY-15));closeButton?.orderFrontRegardless()
    }
}
