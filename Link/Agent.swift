import AppKit
import Security
import Darwin

@_silgen_name("GroundriseNoDialogs") private func disableDialogs()->Int32

// The same independently signed executable owns setup, the keychain entry
// and authorized requests. It has no command to print, export or relay a key.
// No port is opened: it reads from its parent and dies on EOF.
@main @MainActor final class LinkAgent {
    private let connection:Connection
    private var sockets=[String:URLSessionWebSocketTask]()
    private var requests=[String:Task<Void,Never>]()
    private let output=DispatchQueue(label:"Groundrise.Link.Output",qos:.userInitiated)
    init(_ config:Connection){connection=config}
    private static func checkParent()throws {
        let parent=getppid()
        let actual=NSRunningApplication(processIdentifier:parent)?.executableURL?.resolvingSymlinksInPath()
        guard let own=Bundle.main.executableURL?.resolvingSymlinksInPath() else{throw Failure("组件安装不完整。")}
        let expected=own.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("MacOS/Groundrise").resolvingSymlinksInPath()
        guard parent>1,actual?.path==expected.path, isatty(STDOUT_FILENO)==0,isatty(STDIN_FILENO)==0 else{throw Failure("请从 Groundrise 打开连接。")}
        var code:SecCode?
        let attrs=[kSecGuestAttributePid as String:NSNumber(value:parent)]
        var req:SecRequirement?
        guard SecCodeCopyGuestWithAttributes(nil,attrs as CFDictionary,[],&code)==errSecSuccess,let code,
              SecRequirementCreateWithString("identifier \"io.mohui666.Groundrise\"" as CFString,[],&req)==errSecSuccess,
              SecCodeCheckValidity(code,[],req)==errSecSuccess else {throw Failure("Groundrise 签名校验失败。")}
    }
    static func main()async{
        signal(SIGPIPE,SIG_IGN)
        let args=Array(CommandLine.arguments.dropFirst())
        let server=args==["--serve"] || args==["--authorize-session"]
        let interactive=["setup","login","connect","logout","--authorize-session"].contains(args.first ?? "")
        do{
            if !interactive && disableDialogs() != 0 {throw Failure("钥匙串未连接。请点「连接钥匙串」后再试。")}
            if !server {
                if args==["--known"]{exit(Vault.configured ? 0:1)}
                try await CLI.run(args)
                return
            }
            try checkParent()
            let c=try Vault.load(interactive:interactive)
            guard try Connection.url(c.endpoint.absoluteString)==c.endpoint,!c.key.isEmpty else {throw Failure("请重新运行 groundrise setup。")}
            let agent=LinkAgent(c)
            let summary=String(decoding:try JSONEncoder().encode(Profile(url:c.endpoint,model:c.model)),as:UTF8.self)
            agent.emit(LinkMessage(.profile,"",summary))
            let input=AsyncStream<LinkMessage>.makeStream()
            DispatchQueue.global(qos:.userInitiated).async{
                while let line=readLine(),line.utf8.count<12*1024*1024,let message=try? JSONDecoder().decode(LinkMessage.self,from:Data(line.utf8)) {
                    input.continuation.yield(message)
                }
                input.continuation.finish()
            }
            for await message in input.stream {agent.route(message)}
            agent.sockets.values.forEach{$0.cancel(with:.goingAway,reason:nil)}
            agent.requests.values.forEach{$0.cancel()}
        }catch{
            if server {
                if let line=try? LinkMessage(.error,"",error.localizedDescription).line(){try? FileHandle.standardOutput.write(contentsOf:line)}
            }else{FileHandle.standardError.write(Data((error.localizedDescription+"\n").utf8))}
            exit(1)
        }
    }
    func emit(_ frame:LinkMessage){
        guard let line=try? frame.line() else{return}
        output.async{do{try FileHandle.standardOutput.write(contentsOf:line)}catch{exit(0)}}
    }
    private func fail(_ channel:String,_ reason:String){
        let socket=sockets.removeValue(forKey:channel)
        socket?.cancel(with:.goingAway,reason:nil)
        emit(LinkMessage(.error,channel,reason))
    }
    func route(_ msg:LinkMessage){
        let id=msg.channel
        guard !id.isEmpty,id.count<=64 else{return}
        switch msg.kind {
        case .request:
            guard requests[id]==nil else{return}
            requests[id]=Task{
                defer{requests[id]=nil}
                do {
                    guard let obj=try JSONSerialization.jsonObject(with:Data(msg.body.utf8)) as? [String:Any],
                        obj["input"] != nil, obj.keys.allSatisfy({["input","instructions","reasoning","text","max_output_tokens"].contains($0)}) else {throw Failure("无效的模型请求。")}
                    let value=try await Responses.send(connection,obj)
                    if !Task.isCancelled {emit(LinkMessage(.result,id,value))}
                }catch{if !Task.isCancelled{fail(id,error.localizedDescription)}}
            }
        case .open:
            guard connection.endpoint==Connection.standard,sockets[id]==nil,sockets.count<3 else {fail(id,"无法开启实时连接。");return}
            let endpoint:String
            switch msg.body{
            case "speech":endpoint="wss://api.openai.com/v1/realtime?intent=transcription"
            case "screen":endpoint="wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1"
            default:fail(id,"不支持的连接类型。");return
            }
            var request=URLRequest(url:URL(string:endpoint)!)
            request.setValue("Bearer "+connection.key,forHTTPHeaderField:"Authorization")
            let ws=Responses.client.webSocketTask(with:request)
            ws.maximumMessageSize=8*1024*1024
            sockets[id]=ws;ws.resume()
            Task{
                do{
                    while sockets[id]===ws {
                        let event=try await ws.receive()
                        guard sockets[id]===ws else{return}
                        switch event{
                        case .string(let v):emit(LinkMessage(.event,id,v))
                        case .data(let d):emit(LinkMessage(.event,id,String(decoding:d,as:UTF8.self)))
                        @unknown default:continue
                        }
                    }
                }catch{
                    if sockets[id]===ws {fail(id,(ws.response as? HTTPURLResponse)?.statusCode==401 ? "API Key 验证失败。":"实时连接已断开，请重试。")}
                }
            }
        case .send:
            guard let ws=sockets[id] else{return}
            // The client doesn't submit the next packet until this send completes.
            Task{
                do{
                    try await ws.send(.string(msg.body))
                    if sockets[id]===ws{emit(LinkMessage(.delivered,id))}
                }catch{if sockets[id]===ws {fail(id,"发送实时数据失败。")}}
            }
        case .close:
            sockets.removeValue(forKey:id)?.cancel(with:.goingAway,reason:nil)
            requests.removeValue(forKey:id)?.cancel()
        default:break
        }
    }
}
