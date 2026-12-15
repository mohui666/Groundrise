import AppKit
import Security
import LocalAuthentication
import Darwin

enum Vault {
    private static var item:[String:Any]{[kSecClass as String:kSecClassGenericPassword,kSecAttrService as String:"io.mohui666.Groundrise.responses",kSecAttrAccount as String:"current"]}
    static func check(_ code:OSStatus)throws{
        guard code==errSecSuccess else {throw Failure("钥匙串操作失败（\(code)）。请先解锁登录钥匙串。")}
    }
    static func load(interactive:Bool=false)throws->Connection {
        var q=item;q[kSecReturnData as String]=true
        let context=LAContext()
        context.interactionNotAllowed = !interactive
        q[kSecUseAuthenticationContext as String]=context
        var out:CFTypeRef?
        let result=SecItemCopyMatching(q as CFDictionary,&out)
        if result==errSecItemNotFound {throw Failure("请在终端运行 groundrise setup 配置 Responses API。")}
        if result==errSecInteractionNotAllowed || result==errSecAuthFailed || result==errSecUserCanceled {throw Failure("钥匙串未连接。请点「连接钥匙串」后再试。")}
        try check(result)
        guard let data=out as? Data else{throw Failure("请重新配置 API。")}
        return try JSONDecoder().decode(Connection.self,from:data)
    }
    static var configured:Bool {
        var q=item;q[kSecReturnAttributes as String]=true
        var out:CFTypeRef?
        return SecItemCopyMatching(q as CFDictionary,&out)==errSecSuccess
    }
    static func save(_ c:Connection)throws{
        let v=[kSecValueData as String:try JSONEncoder().encode(c)]
        let r=SecItemUpdate(item as CFDictionary,v as CFDictionary)
        if r==errSecItemNotFound {var q=item; q.merge(v){_,b in b};q[kSecAttrLabel as String]="Groundrise Responses API";try check(SecItemAdd(q as CFDictionary,nil))}
        else {try check(r)}
    }
    static func clear()throws {
        let r=SecItemDelete(item as CFDictionary)
        if r != errSecItemNotFound {try check(r)}
    }
}
enum CLI {
    static let help="""
    groundrise setup [--url https://api.openai.com/v1/responses] [--model gpt-6.1-terra]
    groundrise status    查看接口和模型
    groundrise test      用短文本测试连接
    groundrise connect   手动连接已有钥匙串配置
    groundrise practice  打开练习相册
    groundrise logout    从钥匙串删除配置
    groundrise open      唤起浮窗
    """
    static func secret()throws->String {
        guard isatty(STDIN_FILENO)==1 else{throw Failure("请在交互式终端运行 groundrise setup，密钥不可作为命令行参数传入。")}
        var buffer=[CChar](repeating:0,count:2049)
        defer{buffer.withUnsafeMutableBytes{_ = memset_s($0.baseAddress,$0.count,0,$0.count)}}
        guard readpassphrase("API Key（输入隐藏，按回车确认） ",&buffer,buffer.count,RPP_REQUIRE_TTY) != nil else {throw Failure("已取消。")}
        let key=String(cString:buffer).trim
        guard !key.isEmpty,key.count<2048,key.utf8.allSatisfy({$0>32 && $0<127}) else {throw Failure("已取消，密钥未更改。")}
        return key
    }
    @MainActor static func run(_ args:[String])async throws{
        switch args.first {
        case "setup","login":
            var url=Connection.standard,model=Connection.terra
            var a=Array(args.dropFirst())
            while !a.isEmpty {
                guard a.count>=2 else{throw Failure(help)}
                let flag=a.removeFirst(),value=a.removeFirst()
                if flag=="--url"{url=try Connection.url(value)}
                else if flag=="--model" && !value.trim.isEmpty {model=value}
                else {throw Failure(help)}
            }
            print("接口  \(url.absoluteString)\n模型  \(model)\n连接测试仅发送短文本。视觉任务会上传屏幕和指令。官方实时模式通过 OpenAI Realtime 连接发送变化的画面，开启共享语音后也会发送声音，按 API 用量计费。")
            let c=Connection(endpoint:url,model:model,key:try secret())
            try await Responses.test(c);try Vault.save(c)
            print("连接成功。密钥已存入登录钥匙串。")
            DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("io.mohui666.Groundrise.updated"),object:nil,userInfo:nil,deliverImmediately:true)
        case "test":
            try await Responses.test(Vault.load());print("Responses 连接成功。")
        case "connect":
            _=try Vault.load(interactive:true)
            print("已连接。后续使用同一版 GroundriseLink 时，可在系统授权框选择始终允许。")
            DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("io.mohui666.Groundrise.updated"),object:nil,userInfo:nil,deliverImmediately:true)
        case "status":
            guard Vault.configured else {print("尚未配置。运行 groundrise setup");return}
            let c=try Vault.load();print(c.endpoint.absoluteString,c.model)
        case "logout":
            try Vault.clear();print("已移除配置。")
            DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("io.mohui666.Groundrise.logout"),object:nil,userInfo:nil,deliverImmediately:true)
        default:print(help)
        }
    }
}

