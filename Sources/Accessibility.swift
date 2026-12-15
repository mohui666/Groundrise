import AppKit
import ApplicationServices

/// Resolve the visible control in the selected process. A slow AX action can
/// succeed after timing out; never retry it with a second click.
@MainActor enum AssistiveInput {
    struct Destination {
        let pid:pid_t
        let window:CGWindowID
        let frame:CGRect
        let element:AXUIElement?
        @MainActor func event(_ type:NSEvent.EventType,at point:CGPoint,count:Int=1)throws->CGEvent{
            guard window != 0,frame.contains(point),let primary=NSScreen.screens.first else {throw Failure("目标不在当前窗口内。")}
            // A CGEvent constructed directly carries window number 0. AppKit
            // routes NSEvents to the selected NSWindow using window-local
            // pixels flipped against the primary display before conversion.
            let local=CGPoint(x:point.x-frame.minX,y:primary.frame.height-(point.y-frame.minY))
            let released=type == .leftMouseUp || type == .rightMouseUp || type == .mouseMoved
            guard let e=NSEvent.mouseEvent(with:type,location:local,modifierFlags:[],timestamp:ProcessInfo.processInfo.systemUptime,windowNumber:Int(window),context:nil,eventNumber:1,clickCount:count,pressure:released ? 0:1)?.cgEvent else {throw Failure("此控件暂时不支持定向操作。")}
            return e
        }
        @MainActor func wheel(at point:CGPoint,dx:Int32,dy:Int32)throws{
            let event=try event(.mouseMoved,at:point,count:0)
            event.type = .scrollWheel
            event.setIntegerValueField(.scrollWheelEventIsContinuous,value:1)
            event.setIntegerValueField(.scrollWheelEventPointDeltaAxis1,value:Int64(dy))
            event.setIntegerValueField(.scrollWheelEventPointDeltaAxis2,value:Int64(dx))
            event.setIntegerValueField(.scrollWheelEventDeltaAxis1,value:Int64(dy)/10)
            event.setIntegerValueField(.scrollWheelEventDeltaAxis2,value:Int64(dx)/10)
            event.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1,value:Double(dy)/10)
            event.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2,value:Double(dx)/10)
            try post(event)
        }
        @MainActor func post(_ e:CGEvent?) throws{
            guard let e else{throw Failure("无法创建定向事件。")}
            e.setIntegerValueField(.eventSourceUserData,value:Desktop.tag)
            e.postToPid(pid)
        }
    }
    static func attr(_ element:AXUIElement,_ key:String)->CFTypeRef? {
        var value:CFTypeRef?
        guard AXUIElementCopyAttributeValue(element,key as CFString,&value) == .success else{return nil}
        return value
    }
    static func role(_ element:AXUIElement)->String {attr(element,kAXRoleAttribute) as? String ?? ""}
    static func related(_ element:AXUIElement,_ key:String)->AXUIElement? {
        guard let value=attr(element,key),CFGetTypeID(value)==AXUIElementGetTypeID() else{return nil}
        return (value as! AXUIElement)
    }
    static func writable(_ element:AXUIElement,_ key:String)->Bool {
        var result=DarwinBoolean(false)
        return AXUIElementIsAttributeSettable(element,key as CFString,&result) == .success && result.boolValue
    }
    static func target(pid:pid_t,at point:CGPoint)throws->Destination {
        guard pid>0,pid != getpid(),let windows=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] else {throw Failure("无法确定目标窗口。")}
        let app=AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app,0.15)
        var element:AXUIElement?
        if AXUIElementCopyElementAtPosition(app,Float(point.x),Float(point.y),&element) != .success{element=nil}
        if let element {
            var owner:pid_t=0
            guard AXUIElementGetPid(element,&owner) == .success,owner==pid else{throw Failure("目标所属应用已变化，已停止。")}
            if attr(element,kAXEnabledAttribute) as? Bool == false{throw Failure("此控件当前不可用。")}
        }
        for entry in windows {
            guard let bounds=entry[kCGWindowBounds as String] as? NSDictionary,let rect=CGRect(dictionaryRepresentation:bounds),
                  rect.contains(point),let owner=entry[kCGWindowOwnerPID as String] as? NSNumber,owner.int32Value != getpid(),
                  let id=(entry[kCGWindowNumber as String] as? NSNumber)?.uint32Value,
                  (entry[kCGWindowAlpha as String] as? Double ?? 1)>0.01 else{continue}
            if owner.int32Value==pid {return Destination(pid:pid,window:id,frame:rect,element:element)}
            if (entry[kCGWindowLayer as String] as? Int ?? 0)==0{break}
        }
        if let element,[kAXMenuBarItemRole,kAXMenuItemRole].contains(role(element)){
            return Destination(pid:pid,window:0,frame:.zero,element:element)
        }
        throw Failure("没有可安全定向的窗口，已保留你的鼠标位置。")
    }
    static func perform(_ action:String,on e:AXUIElement)throws->Bool {
        var list:CFArray?
        guard AXUIElementCopyActionNames(e,&list) == .success,(list as? [String])?.contains(action)==true else{return false}
        AXUIElementSetMessagingTimeout(e,0.35)
        let result=AXUIElementPerformAction(e,action as CFString)
        switch result{
        case .success:return true
        case .actionUnsupported,.notImplemented:return false
        default:throw Failure("辅助功能没有确认操作结果，已停止，避免重复执行。")
        }
    }
    static func press(_ dest:Destination,kind:Verb)throws->Bool {
        guard let control=dest.element else{return false}
        let r=role(control)
        if kind == .click && [kAXTextFieldRole,kAXTextAreaRole,kAXComboBoxRole].contains(r) && writable(control,kAXFocusedAttribute) {
            return AXUIElementSetAttributeValue(control,kAXFocusedAttribute as CFString,kCFBooleanTrue) == .success
        }
        if kind == .click {
            if try perform(kAXPressAction,on:control) {return true}
            if [kAXStaticTextRole,kAXImageRole].contains(r),let parent=related(control,kAXParentAttribute),[kAXButtonRole,kAXCheckBoxRole,kAXRadioButtonRole,"AXLink"].contains(role(parent)){
                return try perform(kAXPressAction,on:parent)
            }
        } else if kind == .right && ![kAXGroupRole,kAXWindowRole,kAXApplicationRole,kAXScrollAreaRole].contains(r) {
            return try perform(kAXShowMenuAction,on:control)
        } else if kind == .double && ["AXRow","AXCell","AXIcon","AXLink"].contains(r){
            return try perform("AXOpen",on:control)
        }
        return false
    }
    static func scroll(_ dest:Destination,direction:String)throws->Bool {
        var next=dest.element
        for _ in 0..<9{
            guard let current=next else{break}
            if role(current)==kAXScrollAreaRole {
                let attribute=["up","down"].contains(direction) ? kAXVerticalScrollBarAttribute:kAXHorizontalScrollBarAttribute
                if let scrollBar=related(current,attribute),
                   let value=attr(scrollBar,kAXValueAttribute) as? NSNumber,writable(scrollBar,kAXValueAttribute) {
                    let step=["down","right"].contains(direction) ? 0.15 : -0.15
                    let value=NSNumber(value:min(1.0,max(0.0,value.doubleValue+step)))
                    let err=AXUIElementSetAttributeValue(scrollBar,kAXValueAttribute as CFString,value)
                    if err == .success{return true}
                    if err == .cannotComplete{throw Failure("滚动结果不确定，已停止。")}
                }
            }
            if role(current)==kAXWindowRole {break}
            next=related(current,kAXParentAttribute)
        }
        return false
    }
    static func replaceSelection(_ string:String,in element:AXUIElement)throws->Bool {
        guard [kAXTextAreaRole,kAXTextFieldRole,kAXComboBoxRole].contains(role(element)),
            writable(element,kAXSelectedTextAttribute) else{return false}
        let result=AXUIElementSetAttributeValue(element,kAXSelectedTextAttribute as CFString,string as CFString)
        if result == .success{return true}
        if result == .cannotComplete {throw Failure("输入结果不确定，已停止，避免重复。")}
        return false
    }
}
