import AppKit
let folder=URL(fileURLWithPath:".build/AppIcon.iconset")
try FileManager.default.createDirectory(at:folder,withIntermediateDirectories:true)
for w in [16,32,128,256,512] {
    for scale in [1,2]{
        let n=w*scale
        let bitmap=NSBitmapImageRep(bitmapDataPlanes:nil,pixelsWide:n,pixelsHigh:n,bitsPerSample:8,samplesPerPixel:4,hasAlpha:true,isPlanar:false,colorSpaceName:.deviceRGB,bytesPerRow:0,bitsPerPixel:0)!
        let context=NSGraphicsContext(bitmapImageRep:bitmap)!
        NSGraphicsContext.current=context
        context.cgContext.scaleBy(x:CGFloat(n)/1024,y:CGFloat(n)/1024)
        let r=CGRect(x:93,y:93,width:838,height:838)
        NSBezierPath(roundedRect:r,xRadius:192,yRadius:192).addClip()
        NSGradient(colors:[NSColor(srgbRed:0.09,green:0.22,blue:0.8,alpha:1),NSColor(srgbRed:0.12,green:0.64,blue:1,alpha:1),NSColor(srgbRed:0.8,green:0.98,blue:1,alpha:1)])!.draw(in:r,angle:65)
        let p=NSBezierPath()
        p.move(to:CGPoint(x:511,y:799));p.line(to:CGPoint(x:254,y:300));p.line(to:CGPoint(x:511,y:442));p.line(to:CGPoint(x:770,y:300));p.close()
        p.lineJoinStyle = .round;p.lineWidth=48
        NSColor.white.setFill();NSColor.white.setStroke();p.stroke();p.fill()
        let q=NSBezierPath();q.move(to:CGPoint(x:511,y:776));q.line(to:CGPoint(x:511,y:448));q.line(to:CGPoint(x:753,y:316));q.close()
        NSColor(srgbRed:0.73,green:0.89,blue:1,alpha:1).setFill();q.fill()
        context.flushGraphics()
        try bitmap.representation(using:.png,properties:[:])!.write(to:folder.appendingPathComponent("icon_\(w)x\(w)"+(scale==1 ? "":"@2x")+".png"))
    }
}
