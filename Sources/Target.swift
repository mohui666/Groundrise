import AppKit

struct TargetProof {
    let area:CGRect
    let pixels:[UInt8]
    let hit:Hit
    init(_ f:Frame,_ hit:Hit) {
        area=f.area;self.hit=hit;pixels=f.signature(around:hit.rect.center)
    }
    func matches(_ frame:Frame)->Bool{
        area==frame.area && FrameDelta.change(pixels,frame.signature(around:hit.rect.center))<0.025
    }
}

enum Locator {
    /// Resolve text that the model itself identified in the current frame.
    /// Long headings are often split into separate lines or truncated by OCR.
    /// An uncertain match leaves the model's coordinates untouched.
    static func visibleText(_ query:String,in hits:[Hit],hint:CGPoint?)->Hit? {
        let key=query.token
        guard !key.isEmpty else{return nil}
        let exact=hits.filter{$0.label.token==key}
        func choose(_ list:[Hit])->Hit? {
            if list.count==1{return list[0]}
            guard let hint else{return nil}
            let near=list.filter{$0.rect.insetBy(dx:-14,dy:-9).contains(hint)}
            return near.count==1 ? near[0]:nil
        }
        if !exact.isEmpty {return choose(exact)}
        func canonical(_ token:String)->String{
            token.filter{$0.isLetter || $0.isNumber}
        }
        let title=canonical(key)
        guard title.count>=5 else{return nil}
        let tokens=hits.map{($0,canonical($0.label.token))}
        let same=tokens.filter{$0.1==title}
        if !same.isEmpty{return choose(same.map{$0.0})}
        let partial=tokens.filter{(_,line) in
            (title.count>=8 && line.hasPrefix(title)) ||
            (line.count>=15 && title.hasPrefix(line))
        }
        guard let longest=partial.map({$0.1.count}).max() else{return nil}
        return choose(partial.filter{min(title.count,$0.1.count)==min(title.count,longest)}.map{$0.0})
    }
    static func resolve(_ query:String,frame:Frame,seen:[Hit],hint:CGPoint?=nil)async throws->Hit{
        let key=query.token
        let matches=seen.filter{$0.label.token==key}
        if matches.count==1{return matches[0]}
        if matches.count>1 {
            if let hint {
                let near=matches.filter{$0.rect.insetBy(dx:-15,dy:-10).contains(hint)}
                if near.count==1{return near[0]}
            }
            throw Failure("屏幕上有 \(matches.count) 个「\(query)」，请指定其中一个。")
        }
        if !key.isEmpty && (hint==nil || key.count<32) {
            let recovered=try await frame.recover(query,near:hint)
            if recovered.count==1{return recovered[0]}
            if recovered.count>1{throw Failure("同名目标过多，已暂停。")}
        }
        if let hint {
            return Hit(label:query,rect:CGRect(x:hint.x-10,y:hint.y-10,width:20,height:20),inferred:true)
        }
        return try Hit.choose(query,in:seen)
    }
}

// Restrict direct Accessibility lookup to labels in the foreground app.
// No editable values, descriptions of hidden documents or other apps are traversed.
enum VisibleControls {
    static func find(_ title:String,pid:pid_t,area:CGRect) async->Hit?{
        let needle=title.token
        guard !needle.isEmpty,pid>0,pid != getpid(),AXIsProcessTrusted() else{return nil}
        let result=await Task.detached(priority:.userInitiated){()->Hit? in
            let root=AXUIElementCreateApplication(pid)
            AXUIElementSetMessagingTimeout(root,0.06)
            func attr(_ e:AXUIElement,_ name:String)->AnyObject?{
                var out:CFTypeRef?
                if AXUIElementCopyAttributeValue(e,name as CFString,&out) != .success{return nil}
                return out
            }
            func el(_ e:AXUIElement,_ name:String)->AXUIElement?{
                guard let x=attr(e,name),CFGetTypeID(x)==AXUIElementGetTypeID() else{return nil}
                return (x as! AXUIElement)
            }
            func bounds(_ element:AXUIElement)->CGRect?{
                guard let position=attr(element,kAXPositionAttribute),let size=attr(element,kAXSizeAttribute),CFGetTypeID(position)==AXValueGetTypeID(),CFGetTypeID(size)==AXValueGetTypeID() else{return nil}
                var p=CGPoint.zero;var z=CGSize.zero
                guard AXValueGetValue(position as! AXValue,.cgPoint,&p),AXValueGetValue(size as! AXValue,.cgSize,&z),z.width>0,z.height>0 else{return nil}
                return CGRect(origin:p,size:z)
            }
            var todo=[AXUIElement]()
            for key in [kAXMenuBarAttribute,kAXFocusedWindowAttribute] {
                if let x=el(root,key){todo.append(x)}
            }
            var i=0;let start=ProcessInfo.processInfo.systemUptime
            var found=[Hit]()
            while i<todo.count && i<130 {
                guard ProcessInfo.processInfo.systemUptime-start<0.105 else{return nil}
                let e=todo[i];i+=1
                let role=attr(e,kAXRoleAttribute) as? String ?? ""
                if [kAXButtonRole,kAXMenuBarItemRole,kAXCheckBoxRole,kAXRadioButtonRole,kAXPopUpButtonRole,"AXLink"].contains(role) {
                    if let text=(attr(e,kAXTitleAttribute) as? String) ?? (attr(e,kAXDescriptionAttribute) as? String),
                       text.token==needle,let r=bounds(e),area.contains(r.center), r.width<area.width*0.8,
                       (attr(e,kAXEnabledAttribute) as? Bool) != false {
                        var top:AXUIElement?
                        if AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(),Float(r.midX),Float(r.midY),&top) == .success,let top,CFEqual(top,e){
                            found.append(Hit(label:text,rect:r))
                        }
                    }
                } else if ![kAXTextAreaRole,kAXTextFieldRole,kAXMenuRole,"AXWebArea",kAXStaticTextRole].contains(role),todo.count<180,let children=attr(e,kAXChildrenAttribute) as? [AXUIElement] {
                    todo.append(contentsOf:children.prefix(48))
                }
                if found.count>1{return nil}
            }
            return found.count==1 ? found[0] : nil
        }.value
        return result
    }
}

/// Only metadata from text controls is inspected. Never read an entered secret.
enum PrivateInput {
    static let message="请你完成验证。已停止共享。"
    static func requiresHandoff(role:String,subrole:String,labels:[String])->Bool {
        if subrole==kAXSecureTextFieldSubrole || role==kAXSecureTextFieldSubrole {return true}
        guard [kAXTextFieldRole,kAXTextAreaRole,kAXComboBoxRole].contains(role) else{return false}
        let hints=["验证码","动态口令","一次性密码","登录密码","支付密码","解锁密码","安全码","one-timecode","onetimecode","verificationcode","securitycode","passcode","password","2facode","otpcode"]
        return labels.contains{label in
            let key=label.token
            return ["pin","otp","密码","密钥","apikey"].contains(key) || hints.contains(where:key.contains)
        }
    }
    @MainActor static func check(_ field:AXUIElement?)throws{
        guard let field else{return}
        let role=AssistiveInput.role(field)
        guard [kAXTextFieldRole,kAXTextAreaRole,kAXComboBoxRole,kAXSecureTextFieldSubrole].contains(role) else{return}
        let sub=AssistiveInput.attr(field,kAXSubroleAttribute) as? String ?? ""
        let labels=[kAXTitleAttribute,kAXDescriptionAttribute,kAXPlaceholderValueAttribute,kAXIdentifierAttribute].compactMap{
            AssistiveInput.attr(field,$0) as? String
        }
        if requiresHandoff(role:role,subrole:sub,labels:labels) {throw Failure(message)}
    }
}
