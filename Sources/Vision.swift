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
    func recognize() async throws -> [Hit] {
        let job=Task.detached(priority:.userInitiated) {
            let request=VNRecognizeTextRequest()
            request.recognitionLanguages=["zh-Hans","en-US"]
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection=false
            request.minimumTextHeight=0.006
            try VNImageRequestHandler(cgImage:image).perform([request])
            return (request.results ?? []).compactMap { observation -> Hit? in
                guard let top=observation.topCandidates(1).first,top.confidence>0.25 else {return nil}
                let b=observation.boundingBox
                return Hit(label:top.string,rect:CGRect(x:area.minX+b.minX*area.width,y:area.minY+(1-b.maxY)*area.height,width:b.width*area.width,height:b.height*area.height))
            }
        }
        let hits=try await job.value
        try Task.checkCancellation()
        return hits
    }
    func jpeg(limit:CGFloat) throws -> Data {
        let factor=min(1,limit/CGFloat(max(image.width,image.height)))
        let ci=CIImage(cgImage:image).transformed(by:CGAffineTransform(scaleX:factor,y:factor))
        guard let jpg=CIContext().jpegRepresentation(of:ci,colorSpace:CGColorSpaceCreateDeviceRGB(),options:[:]) else {throw Failure("画面编码失败。")}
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
    private let context=CIContext(options:[.cacheIntermediates:false])
    private var buffer:CVPixelBuffer?
    private var failed=false
    func stream(_ stream:SCStream,didStopWithError error:Error) { lock.withLock { failed=true; buffer=nil } }
    func stream(_ stream:SCStream,didOutputSampleBuffer sample:CMSampleBuffer,of type:SCStreamOutputType) {
        guard type == .screen, sample.isValid, let pixel=sample.imageBuffer,
            let attachments=CMSampleBufferGetSampleAttachmentsArray(sample,createIfNecessary:false) as? [[SCStreamFrameInfo:Any]],
            let status=attachments.first?[.status] as? Int, status==SCFrameStatus.complete.rawValue else {return}
        lock.withLock{ buffer=pixel }
    }
    func latest() throws -> CGImage? {
        let (pixel,stopped)=lock.withLock{(buffer,failed)}
        if stopped {throw Failure("屏幕共享已结束。请重试。")}
        guard let pixel else{return nil}
        let ci=CIImage(cvPixelBuffer:pixel)
        return context.createCGImage(ci,from:ci.extent)
    }
}

@MainActor final class Capture {
    private var stream:SCStream?
    private var feed=VideoFeed()
    private var area=CGRect.zero
    private var epoch=0
    func stop(){
        epoch+=1
        let old=stream
        stream=nil; feed=VideoFeed()
        if let old { Task {try? await old.stopCapture()} }
    }
    func frame() async throws -> Frame {
        let id=epoch
        if stream==nil {
            guard CGPreflightScreenCaptureAccess() else {throw Failure("请在设置中开启屏幕录制，然后重新打开 Groundrise。")}
            let content=try await SCShareableContent.excludingDesktopWindows(false,onScreenWindowsOnly:true)
            try Task.checkCancellation()
            let mouse=NSEvent.mouseLocation
            let screen=NSScreen.screens.first{$0.frame.contains(mouse)} ?? NSScreen.main
            let number=screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? UInt32
            guard let display=content.displays.first(where:{$0.displayID==number}) ?? content.displays.first else {throw Failure("未找到显示器。")}
            let own=content.applications.filter{$0.processID==getpid()}
            let filter=SCContentFilter(display:display,excludingApplications:own,exceptingWindows:[])
            filter.includeMenuBar=true
            area=CGDisplayBounds(display.displayID)
            let config=SCStreamConfiguration()
            let scale=min(2,2400/max(area.width,area.height))
            config.width=Int(area.width*scale); config.height=Int(area.height*scale)
            config.minimumFrameInterval=CMTime(value:1,timescale:12)
            config.queueDepth=4; config.showsCursor=false
            config.pixelFormat=kCVPixelFormatType_32BGRA
            let video=SCStream(filter:filter,configuration:config,delegate:feed)
            try video.addStreamOutput(feed,type:.screen,sampleHandlerQueue:DispatchQueue(label:"Groundrise.Video"))
            try await video.startCapture()
            if id != epoch || Task.isCancelled {try? await video.stopCapture(); throw CancellationError()}
            stream=video
        }
        for _ in 0..<60 {
            try Task.checkCancellation()
            if id != epoch {throw CancellationError()}
            if let im=try feed.latest() {return Frame(image:im,area:area)}
            try await Task.sleep(for:.milliseconds(40))
        }
        throw Failure("等待屏幕画面超时。")
    }
}

extension CGRect {
    var center:CGPoint {CGPoint(x:midX,y:midY)}
    @MainActor var flipped:CGRect {CGRect(x:minX,y:(NSScreen.screens.first?.frame.height ?? 0)-maxY,width:width,height:height)}
}
