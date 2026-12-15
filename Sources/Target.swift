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

enum Safety {
    static let consequential=["支付","付款","结账","下单","删除","发送","提交","确认","转账","清空","购买","共享","发布","允许","授权","安装","移除","抹掉","退出","关闭","注销","更改密码","密码","分享","同意","永久","覆盖","移到废纸篓","打赏","send","delete","checkout","pay","submit","buy","share","post","confirm","allow","trash","erase","signout","purchase","publish","remove","grant","replace","password","accept","install","permanent","transfer","empty","subscribe","discard"]
    static func needsReview(_ st:Step,matched:Hit?,inApp:String?,model:Bool)->Bool{
        let text=st.text.token
        let target=matched?.label.token ?? ""
        if st.action == .scroll || st.action == .move{return false}
        if ["com.apple.Terminal","com.googlecode.iterm2","com.apple.ScriptEditor2","com.apple.systempreferences","com.apple.keychainaccess","com.apple.Passwords"].contains(inApp ?? ""){return true}
        if st.action == .key {
            let benign=["cmd+f","cmd+l","cmd+t","cmd+n","cmd+a","cmd+c","cmd+tab","cmd+z","cmd+shift+z","tab","esc","up","down","left","right","pageup","pagedown","home","end","⌘f","⌘n","⌘a","⌘c","⌘l","⌘t"]
            return !benign.contains(text)
        }
        if [.type,.drag,.double,.right].contains(st.action){return true}
        if consequential.contains(where:{text.contains($0) || target.contains($0)}){return true}
        if st.action == .click{
            if target.isEmpty || target != text || matched?.inferred==true{return true}
        }
        return false
    }
}
