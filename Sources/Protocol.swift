import Foundation

struct Failure: LocalizedError {
    let message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}

extension String {
    var trim:String { trimmingCharacters(in:.whitespacesAndNewlines) }
    var clean:String { trim.trimmingCharacters(in:CharacterSet(charactersIn:"“”「」『』‘’\"。！？?!，,")) }
    var token:String { clean.folding(options:[.caseInsensitive,.widthInsensitive],locale:Locale(identifier:"zh_CN")).lowercased().filter { !$0.isWhitespace } }
    func splitOnce(_ separator:String) -> (String,String)? {
        guard let r=range(of:separator) else{return nil}
        return (String(self[..<r.lowerBound]).trim,String(self[r.upperBound...]).trim)
    }
}

struct Connection:Codable {
    let endpoint:URL
    let model:String
    let key:String
    static let standard=URL(string:"wss://api.openai.com/v1/realtime")!
    static let realtimeModel="gpt-realtime-2.1"
    static let transcriptionModel="gpt-live-transcribe"

    // Earlier installations stored the official HTTPS address in Keychain.
    // Read that metadata in place. All new network requests use the fixed WSS endpoint.
    static func supports(_ url:URL)->Bool {
        url==standard || url.absoluteString=="https://api.openai.com/v1/responses"
    }
    static func channel(_ name:String)throws->URL {
        var parts=URLComponents(url:standard,resolvingAgainstBaseURL:false)!
        switch name {
        case "screen":parts.queryItems=[URLQueryItem(name:"model",value:realtimeModel)]
        case "speech":parts.queryItems=[URLQueryItem(name:"intent",value:"transcription")]
        default:throw Failure("不支持的连接类型。")
        }
        guard let url=parts.url else{throw Failure("实时地址无效。")}
        return url
    }
}

// Framed JSON on a private parent/child pipe. Credentials never cross this pipe.
struct LinkMessage:Codable,Sendable {
    enum Kind:String,Codable {case profile,open,send,delivered,event,close,error}
    var kind:Kind
    var channel:String
    var body:String
    init(_ kind:Kind,_ channel:String="",_ body:String=""){self.kind=kind;self.channel=channel;self.body=body}
    func line()throws->Data{
        var bytes=try JSONEncoder().encode(self)
        bytes.append(10)
        return bytes
    }
}

struct Profile:Codable {
    var url:URL
    var model:String
}
