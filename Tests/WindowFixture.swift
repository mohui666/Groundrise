import AppKit

// This is a standalone AppKit process. It contains no network client, disk
// documents, app launchers or actions outside its own disposable controls.
@MainActor final class EventPad:NSView {
    var report:((String)->Void)?
    override var isFlipped:Bool{true}
    override func draw(_ dirtyRect:NSRect){
        NSColor(srgbRed:0.91,green:0.94,blue:0.99,alpha:1).setFill()
        NSBezierPath(roundedRect:bounds,xRadius:18,yRadius:18).fill()
        for (label,x) in [("蓝色起点",60.0),("绿色终点",390.0)]{
            let color=label.hasPrefix("蓝") ? NSColor.systemBlue:NSColor.systemGreen
            color.setFill()
            NSBezierPath(roundedRect:NSRect(x:x,y:48,width:170,height:60),xRadius:14,yRadius:14).fill()
            (label as NSString).draw(at:NSPoint(x:x+42,y:65),withAttributes:[.font:NSFont.systemFont(ofSize:21,weight:.semibold),.foregroundColor:NSColor.white])
        }
    }
    private var origin:CGPoint?
    override func mouseDown(with event:NSEvent){
        origin=convert(event.locationInWindow,from:nil)
        if event.clickCount==2 {report?("double")}
    }
    override func mouseUp(with event:NSEvent){
        let dest=convert(event.locationInWindow,from:nil)
        if let p=origin,p.x<245,dest.x>360{report?("drag")}
        origin=nil
    }
    override func rightMouseDown(with event:NSEvent){report?("right")}
    override func scrollWheel(with event:NSEvent){
        if abs(event.scrollingDeltaY)>0{report?(event.scrollingDeltaY<0 ? "down":"up")}
        if abs(event.scrollingDeltaX)>0{report?(event.scrollingDeltaX<0 ? "rightScroll":"leftScroll")}
    }
}
@main @MainActor final class WindowFixture:NSObject,NSApplicationDelegate,NSTextFieldDelegate {
    var window:NSWindow!
    let edit=NSTextField()
    let report=NSTextField(labelWithString:"等待操作")
    var timeout:Timer?
    var eventMonitor:Any?
    static func main(){
        let app=NSApplication.shared,delegate=WindowFixture()
        app.delegate=delegate
        app.setActivationPolicy(.regular)
        withExtendedLifetime(delegate){app.run()}
    }
    func note(_ event:String){
        report.stringValue="已收到 "+event
        print("FIXTURE "+event);fflush(stdout)
    }
    @objc func button(_ sender:NSButton){note(sender.identifier?.rawValue ?? "clicked")}
    func controlTextDidChange(_ obj:Notification){
        print("FIXTURE length \(edit.stringValue.count)");fflush(stdout)
        if edit.stringValue=="测试内容 42" {note("typed")}
        if edit.stringValue=="测试完成" {note("replaced")}
    }
    func applicationDidFinishLaunching(_ notification:Notification){
        window=NSWindow(contentRect:NSRect(x:0,y:0,width:680,height:440),styleMask:[.titled,.closable],backing:.buffered,defer:false)
        window.title="Groundrise · 独立测试窗口"
        window.appearance=NSAppearance(named:.aqua)
        let menu=NSMenu(),editMenu=NSMenu(title:"编辑")
        menu.addItem(withTitle:"窗口测试",action:nil,keyEquivalent:"").submenu=NSMenu()
        menu.addItem(withTitle:"编辑",action:nil,keyEquivalent:"").submenu=editMenu
        editMenu.addItem(withTitle:"全选",action:#selector(NSText.selectAll(_:)),keyEquivalent:"a")
        NSApp.mainMenu=menu
        eventMonitor=NSEvent.addLocalMonitorForEvents(matching:[.keyDown,.leftMouseDown,.rightMouseDown,.scrollWheel]){[weak self] e in
            if e.type != .keyDown {
                if CommandLine.arguments.contains("--trace"){
                    print("WINDOW",e.windowNumber,e.type.rawValue,e.locationInWindow,e.cgEvent?.location as Any)
                    fflush(stdout)
                }
                return e
            }
            if e.keyCode==0 && e.modifierFlags.contains(.command){
                self?.note("chord")
                DispatchQueue.main.async{if let v=self?.edit.currentEditor(){print("FIXTURE selection",v.selectedRange.length);fflush(stdout)}}
            }
            return e
        }
        window.isReleasedWhenClosed=false
        window.backgroundColor = .white
        let title=NSTextField(labelWithString:"桌面操作测试")
        title.frame=NSRect(x:30,y:374,width:420,height:40);title.font=NSFont.systemFont(ofSize:26,weight:.semibold)
        title.textColor = .black
        window.contentView!.addSubview(title)
        report.frame=NSRect(x:380,y:381,width:260,height:30)
        report.alignment = .right;report.textColor = .darkGray;report.font=NSFont.monospacedSystemFont(ofSize:15,weight:.medium)
        window.contentView!.addSubview(report)
        edit.frame=NSRect(x:32,y:306,width:616,height:46)
        edit.font=NSFont.systemFont(ofSize:20);edit.isEditable=true;edit.placeholderString="仅用于本次中文输入测试"
        edit.delegate=self
        window.contentView!.addSubview(edit)
        let area=EventPad(frame:NSRect(x:30,y:115,width:620,height:158))
        area.report={ [weak self] event in self?.note(event)}
        window.contentView!.addSubview(area)
        for (idx,name) in ["检验左键","切换主题","提交练习"].enumerated(){
            let b=NSButton(title:name,target:self,action:#selector(button(_:)))
            b.identifier=NSUserInterfaceItemIdentifier(["left","theme","reviewed"][idx])
            b.bezelStyle = .rounded;b.bezelColor = .systemIndigo
            b.frame=NSRect(x:24+idx*217,y:30,width:196,height:58)
            b.font=NSFont.systemFont(ofSize:17,weight:.medium)
            b.controlSize = .large
            window.contentView!.addSubview(b)
        }
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApplication.shared.activate(ignoringOtherApps:true)
        window.makeFirstResponder(edit)
        // The window can be closed at any point, including if the runner stops.
        timeout=Timer.scheduledTimer(withTimeInterval:90,repeats:false){_ in DispatchQueue.main.async {NSApp.terminate(nil)}}
        print("FIXTURE ready \(window.windowNumber)")
        fflush(stdout)
        FileHandle.standardInput.readabilityHandler={handle in
            let line=String(decoding:handle.availableData,as:UTF8.self)
            DispatchQueue.main.async{
                if line=="focus\n" {self.window.makeFirstResponder(self.edit);self.note("focus")}
                if line=="end\n" || line.isEmpty {NSApp.terminate(nil)}
            }
        }
    }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender:NSApplication)->Bool{true}
}
