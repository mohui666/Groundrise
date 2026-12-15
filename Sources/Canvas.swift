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
        if index==1 {drawOcean()}
        if index==2 {drawPeaks()}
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

private extension Album {
    func drawOcean(){
        let area=CGRect(x:0,y:0,width:482,height:111)
        NSGradient(colors:[NSColor(hex:0x5596cc),NSColor(hex:0xffc6ac),NSColor(hex:0xffd58d)])!.draw(in:area,angle:90)
        for r:CGFloat in [48,35,24] {
            fill(CGRect(x:167-r,y:64-r,width:2*r,height:2*r),.white.withAlphaComponent(0.1),r)
        }
        fill(CGRect(x:149,y:44,width:36,height:36),NSColor(hex:0xfff7d9),18)
        NSGradient(colors:[NSColor(hex:0x5395b4),NSColor(hex:0x17436c)])!.draw(in:CGRect(x:0,y:65,width:482,height:46),angle:90)
        for i in 0..<88 {
            let k=CGFloat(i),width=2+CGFloat((i*31)%29)
            let y=65+CGFloat(i%46)
            let x=i<42 ? 164+sin(k*1.2)*(y-57)*0.48-width/2:CGFloat(i*41%475)
            fill(CGRect(x:x,y:y,width:width,height:0.85),NSColor(hex:i<42 ? 0xffe6bc:0xc6ecff).withAlphaComponent(i<42 ? 0.72:0.25),0.4)
        }
        let navy=NSColor(hex:0x1c3556)
        polygon([.init(x:318,y:36),.init(x:318,y:77),.init(x:293,y:77)],NSColor(hex:0xfff6e1))
        polygon([.init(x:321,y:47),.init(x:321,y:77),.init(x:338,y:77)],NSColor(hex:0xf9ab83))
        polygon([.init(x:290,y:79),.init(x:342,y:79),.init(x:335,y:85),.init(x:298,y:85)],navy)
        for i in 0..<4 {
            let x=CGFloat(218+i*13),y=CGFloat(35+(i*7)%16)
            let path=NSBezierPath();path.move(to:.init(x:x-5,y:y-2));path.curve(to:.init(x:x+5,y:y-2),controlPoint1:.init(x:x,y:y-2),controlPoint2:.init(x:x,y:y+5));navy.setStroke();path.lineWidth=1.1;path.stroke()
        }
    }
    func drawPeaks(){
        let area=CGRect(x:0,y:0,width:482,height:111)
        NSGradient(colors:[NSColor(hex:0x101839),NSColor(hex:0x284c80),NSColor(hex:0x8ad3ce)])!.draw(in:area,angle:90)
        for i in 0..<240 {
            let x=CGFloat(i)*2
            let y=35+sin(x/58)*13+cos(x/19)*3
            let shade=NSColor(hex:0x6ff6d2).withAlphaComponent(0.26+sin(x/21)*0.10)
            NSGradient(colors:[shade.withAlphaComponent(0),shade])!.draw(in:CGRect(x:x,y:0,width:2,height:y),angle:90)
        }
        for i in 0..<72 {
            let r:CGFloat=i%7==0 ? 1.5:0.78
            fill(CGRect(x:CGFloat(i*67%481),y:CGFloat((i*89)%55),width:r,height:r),.white.withAlphaComponent(0.76),r/2)
        }
        fill(CGRect(x:365,y:16,width:23,height:23),NSColor(hex:0xf5fcff),12)
        func peak(_ x:CGFloat,_ y:CGFloat,_ r:CGFloat,_ dark:Int,_ light:Int){
            let h=111-y
            func p(_ dx:CGFloat,_ dy:CGFloat)->CGPoint{CGPoint(x:x+dx*r,y:y+dy*h)}
            polygon([p(-1,1),p(-0.41,0.42),p(-0.32,0.39),p(0,0),p(0.23,0.20),p(0.32,0.32),p(1,1)],NSColor(hex:dark))
            polygon([p(0,0),p(0.23,0.20),p(0.32,0.32),p(1,1),p(0.41,0.68),p(0.47,0.81),p(0.12,0.41)],NSColor(hex:light))
            polygon([p(-0.41,0.42),p(-0.32,0.39),p(0,0),p(0.23,0.20),p(0.48,0.49),p(0.23,0.33),p(0.28,0.48),p(0,0.18),p(-0.06,0.37),p(-0.14,0.28)],NSColor(hex:0xe4f8fc))
        }
        peak(55,49,110,0x314775,0x627da3);peak(333,39,116,0x334e7e,0x7297ba)
        peak(423,53,112,0x314775,0x627da3);peak(168,38,107,0x253566,0x4f6599);peak(234,16,127,0x151e4a,0x47669a)
        for i in 0...120{
            let x=CGFloat(i*4),h=CGFloat(i*17%22)+max(0,abs(x-241)-110)*0.19
            polygon([CGPoint(x:x-7,y:111),CGPoint(x:x,y:111-h),CGPoint(x:x+7,y:111)],NSColor(hex:0x0b1434))
        }
    }
}
