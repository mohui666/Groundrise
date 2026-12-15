import AppKit
import ScreenCaptureKit

/// A window selection is bound to a WindowServer ID and its owning process.
/// Never replace a closed, minimized or reused window with whichever app is frontmost.
struct WindowBinding:Identifiable,Hashable {
    let id:CGWindowID
    let pid:pid_t
    let title:String
    let bounds:CGRect
    func hash(into hasher:inout Hasher){hasher.combine(id);hasher.combine(pid)}
    static func ==(lhs:Self,rhs:Self)->Bool{
        lhs.id==rhs.id && lhs.pid==rhs.pid && lhs.bounds==rhs.bounds
    }
    @MainActor static func visible()->[WindowBinding]{
        let list=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] ?? []
        return list.compactMap { item in
            guard let n=item[kCGWindowNumber as String] as? NSNumber,
                let proc=item[kCGWindowOwnerPID as String] as? NSNumber,
                proc.int32Value != getpid(),item[kCGWindowLayer as String] as? Int==0,
                let frame=item[kCGWindowBounds as String] as? NSDictionary,let r=CGRect(dictionaryRepresentation:frame),r.width>160,r.height>100 else{return nil}
            let app=(item[kCGWindowOwnerName as String] as? String) ?? "窗口"
            let text=(item[kCGWindowName as String] as? String) ?? ""
            return WindowBinding(id:n.uint32Value,pid:proc.int32Value,title:text.isEmpty ? app:app+" · "+text,bounds:r)
        }
    }
    func valid()->Bool{
        guard let windows=CGWindowListCopyWindowInfo(.optionIncludingWindow,id) as? [[String:Any]] else{return false}
        return windows.contains{item in
            guard let owner=item[kCGWindowOwnerPID as String] as? NSNumber,owner.int32Value==pid,
                  (item[kCGWindowNumber as String] as? NSNumber)?.uint32Value==id,
                  item[kCGWindowIsOnscreen as String] as? Bool==true,
                  let dict=item[kCGWindowBounds as String] as? NSDictionary,let r=CGRect(dictionaryRepresentation:dict) else{return false}
            return r==bounds
        }
    }
    @MainActor func isKeyWindow() ->Bool{
        let root=AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(root,0.12)
        if let w=AssistiveInput.related(root,kAXFocusedWindowAttribute) ?? AssistiveInput.related(root,kAXMainWindowAttribute),
           let pos=AssistiveInput.attr(w,kAXPositionAttribute),let size=AssistiveInput.attr(w,kAXSizeAttribute),
           CFGetTypeID(pos)==AXValueGetTypeID(),CFGetTypeID(size)==AXValueGetTypeID() {
            var p=CGPoint.zero,z=CGSize.zero
            if AXValueGetValue(pos as! AXValue,.cgPoint,&p),AXValueGetValue(size as! AXValue,.cgSize,&z){
                let matches=abs(p.x-bounds.minX)<3 && abs(p.y-bounds.minY)<3 && abs(z.width-bounds.width)<3 && abs(z.height-bounds.height)<3
                guard matches else{return false}
                // Identical-sized windows cannot be distinguished from geometry alone.
                let candidates=Self.visible().filter{$0.pid==pid && $0.bounds==bounds}
                guard candidates.count>1 else{return true}
                let title=AssistiveInput.attr(w,kAXTitleAttribute) as? String ?? ""
                return !title.isEmpty && candidates.filter{$0.title.hasSuffix(title)}.map{$0.id} == [id]
            }
        }
        return Self.visible().filter{$0.pid==pid}.map{$0.id} == [id]
    }
    @MainActor var inFront:Bool{Desktop.front?.processIdentifier==pid && isKeyWindow()}
    @MainActor func requireAvailable(key:Bool=false)throws{
        guard valid(),(!key || isKeyWindow()) else{throw Failure("锁定窗口已经关闭、移动或切换，请重新选择窗口。")}
    }
}
