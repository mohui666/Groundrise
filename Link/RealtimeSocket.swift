import Foundation

private final class PreventRedirect:NSObject,URLSessionTaskDelegate {
    func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,newRequest request:URLRequest,completionHandler:@escaping (URLRequest?)->Void) {
        completionHandler(nil)
    }
}

enum RealtimeSocket {
    private static let client:URLSession = {
        let config=URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest=75
        config.urlCache=nil
        config.httpShouldSetCookies=false
        return URLSession(configuration:config,delegate:PreventRedirect(),delegateQueue:nil)
    }()

    static func make(_ connection:Connection,channel:String)throws->URLSessionWebSocketTask {
        guard connection.endpoint==Connection.standard else{throw Failure("请重新配置 OpenAI Realtime。")}
        var request=URLRequest(url:try Connection.channel(channel))
        request.setValue("Bearer "+connection.key,forHTTPHeaderField:"Authorization")
        return client.webSocketTask(with:request)
    }

    /// Verify the actual session handshake. No screen, audio or user prompt
    /// is created, and no key is saved before the service accepts the update.
    static func test(_ connection:Connection)async throws {
        let socket=try make(connection,channel:"screen")
        socket.resume()
        let timeout=Task{
            do{try await Task.sleep(for:.seconds(16))}catch{return}
            socket.cancel(with:.goingAway,reason:nil)
        }
        defer{timeout.cancel();socket.cancel(with:.normalClosure,reason:nil)}
        do{
            try await socket.send(.string(#"{"type":"session.update","session":{"type":"realtime","output_modalities":["text"]}}"#))
            while true{
                let event=try await socket.receive()
                let data:Data
                switch event {
                case .data(let bytes):data=bytes
                case .string(let text):data=Data(text.utf8)
                @unknown default:continue
                }
                let packet=try JSONSerialization.jsonObject(with:data) as? [String:Any]
                switch packet?["type"] as? String {
                case "session.updated":return
                case "error":
                    let error=packet?["error"] as? [String:Any]
                    switch error?["code"] as? String {
                    case "invalid_api_key","invalid_request_error.invalid_api_key":throw Failure("API Key 验证失败。")
                    case "insufficient_quota","rate_limit_exceeded":throw Failure("API 用量或速率已达上限。")
                    default:throw Failure("Realtime 拒绝了连接，请检查项目的模型权限。")
                    }
                default:continue
                }
            }
        }catch let error as Failure{throw error}
        catch{
            switch (socket.response as? HTTPURLResponse)?.statusCode {
            case 401:throw Failure("API Key 验证失败。")
            case 403:throw Failure("当前项目没有 Realtime 访问权限。")
            case 429:throw Failure("API 用量或速率已达上限。")
            default:throw Failure("Realtime 握手未完成，请检查网络。")
            }
        }
    }
}
