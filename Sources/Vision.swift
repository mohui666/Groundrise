import AppKit
import Vision
import ScreenCaptureKit
import CoreImage

struct Frame: @unchecked Sendable {
    let image:CGImage
    // Display coordinates use points, origin at the upper left of the primary screen.
    let area:CGRect
    func location(_ x:Int,_ y:Int) throws -> CGPoint {
        guard (0...1000).contains(x),(0...1000).contains(y) else {throw Failure("坐标超出屏幕。")}
        return CGPoint(x:area.minX+area.width*CGFloat(x)/1000,y:area.minY+area.height*CGFloat(y)/1000)
    }
    func recognize(region:CGRect?=nil) async throws -> [Hit] {
        let job=Task.detached(priority:.userInitiated) {
            let request=VNRecognizeTextRequest()
            if let region {request.regionOfInterest=region}
            request.recognitionLanguages=["zh-Hans","en-US"]
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection=false
            request.minimumTextHeight=0.006
            try VNImageRequestHandler(cgImage:image).perform([request])
            return (request.results ?? []).compactMap { observation -> Hit? in
                guard let top=observation.topCandidates(1).first,top.confidence>0.25 else {return nil}
                // Vision normalizes a result to the request's region of interest.
                // Map it back into the full display before flipping the Y axis.
                let b=observation.boundingBox
                let roi=region ?? CGRect(x:0,y:0,width:1,height:1)
                let rect=CGRect(x:area.minX+(roi.minX+b.minX*roi.width)*area.width,
                                y:area.minY+(1-roi.minY-b.maxY*roi.height)*area.height,
                                width:b.width*roi.width*area.width,height:b.height*roi.height*area.height)
                guard area.contains(rect.center) else{return nil}
                return Hit(label:top.string,rect:rect)
            }
        }
        let hits=try await job.value
        try Task.checkCancellation()
        return hits
    }
    // A second pass changes the detector's scale and text grouping. It is
    // only used when a specific label is missing in the first pass.
    func recover(_ query:String, near:CGPoint?) async throws->[Hit] {
        let tiles:[CGRect]
        if let p=near {
            let x=(p.x-area.minX)/area.width
            let y=1-(p.y-area.minY)/area.height
            let w=min(0.72,max(0.25,360/area.width)),h=min(0.64,max(0.2,190/area.height))
            tiles=[CGRect(x:min(1-w,max(0,x-w/2)),y:min(1-h,max(0,y-h/2)),width:w,height:h),
                   CGRect(x:x<0.5 ? 0:0.5,y:y<0.5 ? 0:0.5,width:0.5,height:0.5)]
        }else{
            tiles=[CGRect(x:0,y:0,width:0.53,height:0.53),CGRect(x:0.5,y:0,width:0.5,height:0.5),CGRect(x:0,y:0.47,width:0.53,height:0.53),CGRect(x:0.47,y:0.47,width:0.53,height:0.53)]
        }
        let key=query.token
        guard !key.isEmpty else{return []}
        var result=[Hit]()
        for region in tiles{
            try Task.checkCancellation()
            let part=try await recognize(region:region)
            for hit in part where hit.label.token==key {
                if !result.contains(where:{$0.rect.intersects(hit.rect)}){result.append(hit)}
            }
            if near != nil && !result.isEmpty {break}
        }
        return result
    }
    func jpeg(limit:CGFloat) throws -> Data {
        let factor=min(1,limit/CGFloat(max(image.width,image.height)))
        let ci=CIImage(cgImage:image).transformed(by:CGAffineTransform(scaleX:factor,y:factor))
        guard let jpg=Self.encoder.jpegRepresentation(of:ci,colorSpace:CGColorSpaceCreateDeviceRGB(),options:[:]) else {throw Failure("画面编码失败。")}
        return jpg
    }
    func signature(around point:CGPoint?=nil) -> [UInt8] {
        var pixels=[UInt8](repeating:0,count:32*20)
        let zone=point.map{CGRect(x:$0.x-48,y:$0.y-24,width:96,height:48).intersection(area)} ?? area
        let crop=CGRect(x:(zone.minX-area.minX)/area.width*CGFloat(image.width),y:(zone.minY-area.minY)/area.height*CGFloat(image.height),width:zone.width/area.width*CGFloat(image.width),height:zone.height/area.height*CGFloat(image.height))
        guard let portion=image.cropping(to:crop), let c=CGContext(data:&pixels,width:32,height:20,bitsPerComponent:8,bytesPerRow:32,space:CGColorSpaceCreateDeviceGray(),bitmapInfo:0) else {return []}
        c.interpolationQuality = .high
        c.draw(portion,in:CGRect(x:0,y:0,width:32,height:20))
        return pixels
    }
    func matches(_ other:Frame,at p:CGPoint?) -> Bool {
        let a=signature(around:p), b=other.signature(around:p)
        return area==other.area && !a.isEmpty && a.count==b.count && zip(a,b).filter{abs(Int($0)-Int($1))>20}.count<20
    }
}

final class VideoFeed:NSObject,SCStreamOutput,SCStreamDelegate,@unchecked Sendable {
    private let lock=NSLock()
    private static let context=CIContext(options:[.cacheIntermediates:false])
    private var buffer:CVPixelBuffer?
    private var failed=false
    private var count:UInt64=0
    var sequence:UInt64 {lock.withLock{count}}
    func stream(_ stream:SCStream,didStopWithError error:Error) { lock.withLock { failed=true; buffer=nil;count &+= 1 } }
    func stream(_ stream:SCStream,didOutputSampleBuffer sample:CMSampleBuffer,of type:SCStreamOutputType) {
        guard type == .screen, sample.isValid, let pixel=sample.imageBuffer,
            let attachments=CMSampleBufferGetSampleAttachmentsArray(sample,createIfNecessary:false) as? [[SCStreamFrameInfo:Any]],
            let status=attachments.first?[.status] as? Int, status==SCFrameStatus.complete.rawValue else {return}
        lock.withLock{ buffer=pixel;count &+= 1 }
    }
    func latest() throws -> CGImage? {
        let (pixel,stopped)=lock.withLock{(buffer,failed)}
        if stopped {throw Failure("屏幕共享已结束。请重试。")}
        guard let pixel else{return nil}
        let ci=CIImage(cvPixelBuffer:pixel)
        return Self.context.createCGImage(ci,from:ci.extent)
    }
}

@MainActor final class Capture {
    var binding:WindowBinding? {didSet{if oldValue != binding{stop()}}}
    private var stream:SCStream?
    private var feed=VideoFeed()
    private var area=CGRect.zero
    private var epoch=0
    private var starting=false
    private var cached:(UInt64,Frame)?
    var sequence:UInt64 {feed.sequence}
    func stop(){
        epoch+=1;cached=nil;starting=false
        let old=stream
        stream=nil; if old != nil {feed=VideoFeed()}
        if let old { Task {try? await old.stopCapture()} }
    }
    func frame() async throws -> Frame {
        let id=epoch
        while starting && epoch==id {try await Task.sleep(for:.milliseconds(12))}
        guard id==epoch else{throw CancellationError()}
        if stream==nil {
            starting=true
            defer {if epoch==id{starting=false}}
            guard CGPreflightScreenCaptureAccess() else {throw Failure("请在设置中开启屏幕录制，然后重新打开 Groundrise。")}
            let content=try await SCShareableContent.excludingDesktopWindows(false,onScreenWindowsOnly:true)
            guard epoch==id else{throw CancellationError()}
            try Task.checkCancellation()
            let filter:SCContentFilter
            if let binding {
                try binding.requireAvailable()
                guard let window=content.windows.first(where:{$0.windowID==binding.id && $0.owningApplication?.processID==binding.pid}) else{throw Failure("共享窗口不可用。")}
                filter=SCContentFilter(desktopIndependentWindow:window)
                area=window.frame
            }else{
            let mouse=NSEvent.mouseLocation
            let screen=NSScreen.screens.first{$0.frame.contains(mouse)} ?? NSScreen.main
            let number=screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? UInt32
            guard let display=content.displays.first(where:{$0.displayID==number}) ?? content.displays.first else {throw Failure("未找到显示器。")}
            let own=content.applications.filter{$0.processID==getpid()}
            filter=SCContentFilter(display:display,excludingApplications:own,exceptingWindows:[])
            filter.includeMenuBar=true
            area=CGDisplayBounds(display.displayID)
            }
            let config=SCStreamConfiguration()
            config.ignoreShadowsSingleWindow=true
            let scale=min(2,2400/max(area.width,area.height))
            config.width=Int(area.width*scale); config.height=Int(area.height*scale)
            config.minimumFrameInterval=CMTime(value:1,timescale:60)
            config.queueDepth=4; config.showsCursor=false
            config.pixelFormat=kCVPixelFormatType_32BGRA
            feed=VideoFeed()
            let video=SCStream(filter:filter,configuration:config,delegate:feed)
            try video.addStreamOutput(feed,type:.screen,sampleHandlerQueue:DispatchQueue(label:"Groundrise.Video"))
            try await video.startCapture()
            if id != epoch || Task.isCancelled {try? await video.stopCapture(); throw CancellationError()}
            stream=video
        }
        for _ in 0..<60 {
            try Task.checkCancellation()
            if id != epoch {throw CancellationError()}
            let count=feed.sequence
            if let cached,cached.0==count {return cached.1}
            if let im=try feed.latest() {let current=Frame(image:im,area:area);cached=(count,current);return current}
            try await Task.sleep(for:.milliseconds(40))
        }
        throw Failure("等待屏幕画面超时。")
    }
}

extension CGRect {
    var center:CGPoint {CGPoint(x:midX,y:midY)}
    @MainActor var flipped:CGRect {CGRect(x:minX,y:(NSScreen.screens.first?.frame.height ?? 0)-maxY,width:width,height:height)}
}

extension Frame {
    private static let encoder=CIContext(options:[.cacheIntermediates:false])
    func streamJPEG(limit:CGFloat)throws->Data{
        let scale=min(1,limit/CGFloat(max(image.width,image.height)))
        let ci=CIImage(cgImage:image).transformed(by:CGAffineTransform(scaleX:scale,y:scale))
        let option=CIImageRepresentationOption(rawValue:kCGImageDestinationLossyCompressionQuality as String)
        guard let data=Self.encoder.jpegRepresentation(of:ci,colorSpace:CGColorSpaceCreateDeviceRGB(),options:[option:0.57]) else {throw Failure("画面压缩失败。")}
        if data.count>72000 && limit>710 {return try streamJPEG(limit:limit*0.75)}
        return data
    }
}

extension Frame {
    /// Passive observation only. Never turn a label into an action here.
    /// The model sees positions in the same coordinate system as its mouse.
    func landmarks()async throws->String{
        let hits=try await recognize()
        let sorted=hits.filter{(1...18).contains($0.label.count)}.sorted { a,b in
            let row1=Int((a.rect.midY-area.minY)/16),row2=Int((b.rect.midY-area.minY)/16)
            return row1==row2 ? a.rect.midX<b.rect.midX:row1<row2
        }
        var cells=Set<Int>()
        var lines=[String]()
        for hit in sorted {
            let x=Int(((hit.rect.midX-area.minX)*1000/area.width).rounded())
            let y=Int(((hit.rect.midY-area.minY)*1000/area.height).rounded())
            guard cells.insert(y/40*32+x/44).inserted else{continue}
            lines.append("\(x),\(y) "+String(reflecting:hit.label))
            if lines.count>=55 {break}
        }
        return lines.joined(separator:" | ")
    }
}
