import AppKit
import Foundation

@MainActor final class Gateway:ObservableObject {
    static let shared=Gateway()
    static var helper:URL {Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/GroundriseLink")}
    @Published private(set) var needsLink=false
    @Published private(set) var status="按需连接"
    private var process:Process?
    private var stdin:FileHandle?
    private var profile:Connection?
    private var waiting=[CheckedContinuation<Connection,Error>]()
    private var routes=[String:(LinkMessage)->Void]()
    private var lastError:String?
    private let writes=DispatchQueue(label:"Groundrise.Pipe",qos:.userInitiated)
    var configured:Bool {status != "尚未配置"}
    func connection(interactive:Bool=false)async throws->Connection {
        if let profile {return profile}
        if !interactive,let lastError {throw Failure(lastError)}
        if process==nil {
            do {try start(interactive,executable:Self.helper)}
            catch{throw Failure("未能启动 GroundriseLink，请重新安装应用。")}
        }
        let config:Connection=try await withCheckedThrowingContinuation{cont in waiting.append(cont)}
        try Task.checkCancellation()
        return config
    }
    private func start(_ interactive:Bool,executable:URL)throws{
        let p=Process(),input=Pipe(),output=Pipe()
        p.executableURL=executable
        p.arguments=[interactive ? "--authorize-session":"--serve"]
        p.standardInput=input;p.standardOutput=output
        try p.run()
        stdin=input.fileHandleForWriting;process=p;status="连接中";lastError=nil
        let file=output.fileHandleForReading
        Task.detached(priority:.userInitiated){[weak self] in
            var buffer=Data()
            do {
                while true {
                    let next=file.availableData;guard !next.isEmpty else{break}
                    buffer.append(next)
                    while let idx=buffer.firstIndex(of:10) {
                        let item=try JSONDecoder().decode(LinkMessage.self,from:buffer[..<idx])
                        buffer.removeSubrange(...idx)
                        await self?.handle(item,origin:p)
                    }
                    if buffer.count>16*1024*1024 {break}
                }
            }catch{}
            await self?.terminated(p)
        }
    }
    private func terminated(_ p:Process) {
        if process===p {reset("连接组件已退出，请重试。")}
    }
    private func handle(_ event:LinkMessage,origin:Process){
        guard process===origin else{return}
        if event.channel.isEmpty {
            if event.kind == .profile,let info=try? JSONDecoder().decode(Profile.self,from:Data(event.body.utf8)) {
                guard Connection.supports(info.url) else{reset("请运行 groundrise setup 配置 OpenAI Realtime。");return}
                let c=Connection(endpoint:Connection.standard,model:Connection.realtimeModel,key:"")
                profile=c;needsLink=false;status="已连接";lastError=nil
                let parked=waiting;waiting=[]
                parked.forEach{$0.resume(returning:c)}
            }else{
                let msg=event.body.isEmpty ? "无法开启模型连接。":event.body
                // A local build can include the user's previously paired helper.
                // It is never asked for a key. It can only open a Realtime channel.
                let paired=Self.helper.deletingLastPathComponent().appendingPathComponent("GroundrisePaired")
                if msg.contains("钥匙串未连接"),origin.executableURL==Self.helper,
                   origin.arguments==["--serve"],FileManager.default.isExecutableFile(atPath:paired.path) {
                    let old=stdin
                    do{
                        try start(false,executable:paired)
                        writes.async{try? old?.close()}
                        return
                    }catch{}
                }
                reset(msg)
                needsLink=msg.contains("钥匙串")
                if needsLink {status="待授权";lastError=msg}
                else if msg.contains("groundrise setup"){status="尚未配置";lastError=msg}
            }
            return
        }
        routes[event.channel]?(event)
    }
    func reset(_ reason:String="连接已关闭。") {
        status="按需连接";profile=nil;lastError=nil;needsLink=false
        let input=stdin;stdin=nil;process=nil
        writes.async{try? input?.close()}
        let callbacks=routes;routes=[:]
        let waiters=waiting;waiting=[]
        for w in waiters {w.resume(throwing:Failure(reason))}
        for (k,r) in callbacks {r(LinkMessage(.error,k,reason))}
    }
    func open(_ type:String,handler:@escaping (LinkMessage)->Void)throws->String {
        guard profile != nil else{throw Failure("实时连接尚未准备好。")}
        let id=UUID().uuidString
        routes[id]=handler
        send(LinkMessage(.open,id,type))
        return id
    }
    func send(_ message:LinkMessage) {
        guard let pipe=stdin,let origin=process,let data=try? message.line() else{return}
        writes.async{[weak self] in
            do{try pipe.write(contentsOf:data)}
            catch{Task{@MainActor in self?.terminated(origin)}}
        }
    }
    func close(_ id:String){routes[id]=nil;send(LinkMessage(.close,id))}
}
