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
        if result==errSecItemNotFound {throw Failure("请在终端运行 groundrise setup 配置 OpenAI Realtime。")}
        if result==errSecInteractionNotAllowed || result==errSecAuthFailed || result==errSecUserCanceled {throw Failure("钥匙串未连接。请点「连接钥匙串」后再试。")}
        try check(result)
        guard let data=out as? Data else{throw Failure("请重新配置 API。")}
        let saved=try JSONDecoder().decode(Connection.self,from:data)
        guard Connection.supports(saved.endpoint),!saved.key.isEmpty else{throw Failure("请重新运行 groundrise setup 配置 OpenAI Realtime。")}
        return Connection(endpoint:Connection.standard,model:Connection.realtimeModel,key:saved.key)
    }
    static var configured:Bool {
        var q=item;q[kSecReturnAttributes as String]=true
        var out:CFTypeRef?
        return SecItemCopyMatching(q as CFDictionary,&out)==errSecSuccess
    }
    static func save(_ c:Connection)throws{
        let v=[kSecValueData as String:try JSONEncoder().encode(c)]
        let r=SecItemUpdate(item as CFDictionary,v as CFDictionary)
        if r==errSecItemNotFound {var q=item; q.merge(v){_,b in b};q[kSecAttrLabel as String]="Groundrise Realtime API";try check(SecItemAdd(q as CFDictionary,nil))}
        else {try check(r)}
    }
    static func clear()throws {
        let r=SecItemDelete(item as CFDictionary)
        if r != errSecItemNotFound {try check(r)}
    }
}
enum CLI {
    static let help="""
    groundrise setup     隐藏输入 API Key，验证 Realtime 后存入钥匙串
    groundrise status    查看配置及模型
    groundrise test      测试 Realtime 连接，不采集屏幕或声音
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
            guard args.count==1 else{throw Failure(help)}
            print("OpenAI Realtime · \(Connection.realtimeModel)\n测试仅建立实时连接。执行任务时会向 OpenAI 发送指令和共享画面，实时语音模式还会发送音频，按 API 用量计费。")
            let c=Connection(endpoint:Connection.standard,model:Connection.realtimeModel,key:try secret())
            try await RealtimeSocket.test(c)
            try Vault.save(c)
            print("连接成功。密钥已存入登录钥匙串。")
            DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("io.mohui666.Groundrise.updated"),object:nil,userInfo:nil,deliverImmediately:true)
        case "test":
            try await RealtimeSocket.test(Vault.load())
            print("Realtime 已连接 · "+Connection.realtimeModel)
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

