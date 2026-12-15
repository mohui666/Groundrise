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
    static let standard=URL(string:"https://api.openai.com/v1/responses")!
    static let terra="gpt-6.1-terra"
    static func url(_ str:String)throws->URL {
        guard let c=URLComponents(string:str),let host=c.host,!host.isEmpty,c.scheme=="https",c.user==nil,c.password==nil,c.query==nil,c.fragment==nil,let url=c.url else {throw Failure("请输入不含密钥或查询参数的 HTTPS 地址。")}
        if url.path.hasSuffix("/responses"){return url}
        if url.path.isEmpty || url.path=="/" {return url.appendingPathComponent("v1/responses")}
        return url.appendingPathComponent("responses")
    }
}

final class PreventRedirect:NSObject,URLSessionTaskDelegate {
    func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,newRequest request:URLRequest,completionHandler:@escaping (URLRequest?)->Void){completionHandler(nil)}
}

enum Responses {
    static let client:URLSession = {
        let c=URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest=75;c.urlCache=nil;c.httpShouldSetCookies=false
        return URLSession(configuration:c,delegate:PreventRedirect(),delegateQueue:nil)
    }()
    static func request(_ config:Connection,body:[String:Any])throws->URLRequest{
        var req=URLRequest(url:config.endpoint)
        req.httpMethod="POST"
        req.setValue("Bearer "+config.key,forHTTPHeaderField:"Authorization")
        req.setValue("application/json",forHTTPHeaderField:"Content-Type")
        var obj=body;obj["model"]=config.model;obj["store"]=false
        req.httpBody=try JSONSerialization.data(withJSONObject:obj)
        return req
    }
    static func text(_ data:Data,_ status:Int)throws->String{
        switch status {
        case 200..<300:break
        case 401:throw Failure("API Key 验证失败（401）。")
        case 403:throw Failure("当前 Key 无权访问该模型或接口（403）。")
        case 404:throw Failure("请检查 Responses 地址和模型 ID（404）。")
        case 429:throw Failure("请求限速或 API 余额不足（429）。")
        default:throw Failure("Responses 请求失败（HTTP \(status)），请检查接口是否支持所选模型和结构化输出。")
        }
        guard let obj=try JSONSerialization.jsonObject(with:data) as? [String:Any],obj["error"] as? [String:Any]==nil,(obj["status"] as? String ?? "completed")=="completed" else {throw Failure("模型未完成响应，已暂停。")}
        for item in obj["output"] as? [[String:Any]] ?? [] where item["type"] as? String=="message" {
            for part in item["content"] as? [[String:Any]] ?? [] {
                if part["type"] as? String=="refusal" {throw Failure("模型拒绝了这项操作。")}
                if part["type"] as? String=="output_text",let str=part["text"] as? String {return str}
            }
        }
        if let str=obj["output_text"] as? String {return str}
        throw Failure("接口没有返回 Responses 文本。")
    }
    static func send(_ c:Connection,_ body:[String:Any]) async throws->String {
        let (data,reply)=try await client.data(for:request(c,body:body))
        try Task.checkCancellation()
        return try text(data,(reply as? HTTPURLResponse)?.statusCode ?? 0)
    }
    static func test(_ c:Connection)async throws{
        let value=try await send(c,["input":"Reply only with the two letters OK.","max_output_tokens":64,"reasoning":["effort":"none"]])
        guard value.trim.uppercased().hasPrefix("OK") else {throw Failure("接口未返回预期的测试结果。")}
    }
}


// Framed JSON on a private parent/child pipe. Credentials never cross this pipe.
struct LinkMessage:Codable,Sendable {
    enum Kind:String,Codable {case connect,profile,open,send,delivered,event,close,request,result,error}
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
