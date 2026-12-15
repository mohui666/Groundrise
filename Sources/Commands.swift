import Foundation

struct Failure: LocalizedError {
    let message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}

enum Verb: String, Codable, CaseIterable {
    case circle, arrow, box, note, clear, click, double, right, move, drag, type, key, scroll, open, wait, done, ask, style, stop, read
    var mutates: Bool { [.click,.double,.right,.move,.drag,.type,.key,.scroll,.open].contains(self) }
    var targeted: Bool { [.click,.double,.right,.move,.drag,.circle,.arrow,.box].contains(self) }
    var name: String {
        switch self {
        case .circle: return "圈出"
        case .box: return "框选"
        case .arrow: return "指向"
        case .click: return "点击"
        case .right: return "右击"
        case .double: return "双击"
        case .move: return "移到"
        case .drag: return "拖动"
        case .type: return "输入"
        case .open: return "打开"
        case .key: return "按键"
        case .scroll: return "滚动"
        default: return ""
        }
    }
}

struct Step: Codable, Equatable {
    var action: Verb
    var text: String
    var x: Int?
    var y: Int?
    var endX: Int?
    var endY: Int?
    init(_ action:Verb,_ text:String = "") { self.action=action; self.text=text }
    var summary:String { "\(action.name) \(text)" }
    var sensitive:Bool {
        let s = text.lowercased()
        return [.key,.type,.drag,.right,.double].contains(action) ||
            ["支付","删除","发送","提交","确认","转账","清空","购买","共享","发布","允许","授权","安装","移除","抹掉","send","delete","checkout","pay","submit","buy","share","post","confirm","allow","trash"].contains { s.contains($0) }
    }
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

enum Commands {
    static let words:[(Verb,[String])] = [
        (.clear,["清除标注","清空标注","清除标记","清掉标注","清除箭头","清除所有标注","clear annotations"]),
        (.stop,["停","停止","停下","取消","停止操作","stop"]),
        (.read,["读屏","屏幕上有什么","读取屏幕","识别屏幕文字"]),
        (.wait,["等待","等一下"]),
        (.note,["写个便签","添加便签","显示文字","写上","便签","留言","note "]),
        (.drag,["拖动","拖拽","拖","drag "]),
        (.circle,["帮我圈出","圈出来","圈出","圈一下","标出","标记","找到","找一下","找出","高亮","circle ","find "]),
        (.box,["框出","框选","框住","box "]),
        (.arrow,["画箭头指向","箭头指向","指一下","指向","指出","point to "]),
        (.double,["双击","double click "]),(.right,["右键点击","右键单击","右击","右键","right click "]),
        (.move,["移动鼠标到","鼠标移到","移到","move to "]),
        (.click,["点击一下","单击","点击","点一下","按一下","点开","点","click "]),
        (.type,["输入文字","输入","键入","打字","type "]),
        (.key,["快捷键","按下","按","press "]),
        (.open,["切换到","启动","打开应用","打开","open "])
    ]
    static func parse(_ raw:String) -> [Step]? {
        var s=raw.trim
        for prefix in ["请","帮我","麻烦你","给我","先"] where s.hasPrefix(prefix) {s=String(s.dropFirst(prefix.count)).trim}
        guard !s.isEmpty else {return nil}
        let literal=["输入","键入","打字","便签","type ","note "].contains {s.lowercased().hasPrefix($0)}
        for sep in ["，然后",",然后","，接着","，再","；","然后","接着","再"," and then "," then "] where !literal || ["，然后","；"].contains(sep) {
            if let (a,b)=s.splitOnce(sep), !a.isEmpty, !b.isEmpty, let first=parse(a), let second=parse(b) {
                return first+second
            }
        }
        if (s.contains("背景") || s.contains("文字颜色") || s.contains("字体") || s.contains("文字改") || s.contains("字色")) && ["白","黑","黄","红","蓝","紫","绿","橙","粉"].contains(where:s.contains) && !literal {
            return [Step(.style,s)]
        }
        let t=s.clean
        for suffix in ["按钮在哪里","在哪里","在哪儿","在哪","怎么找"] where t.hasSuffix(suffix) {
            return [Step(.circle,String(t.dropLast(suffix.count)).clean)]
        }
        if ["收藏这张","收藏这张照片","把这张照片收藏起来","收藏","取消收藏","下一张","上一张","换一张"].contains(t) {
            return [Step(.click,t.contains("取消") ? "取消收藏" : t.contains("收藏") ? "收藏" : t=="上一张" ? "上一张" : "下一张")]
        }
        for (dir,patterns) in [("down",["向下滚动","下滚","往下滚","向下翻","下滑","scroll down"]),("up",["向上滚动","上滚","往上滚","向上翻","上滑","scroll up"]),("left",["向左滚动","scroll left"]),("right",["向右滚动","scroll right"])] {
            if patterns.contains(t.lowercased()){return [Step(.scroll,dir)]}
        }
        for (action,patterns) in words {
            for p in patterns where s.lowercased().hasPrefix(p) {
                if [.stop,.read,.clear,.wait].contains(action) {
                    if t.lowercased()==p { return [Step(action)] }; continue
                }
                var arg = String(s.dropFirst(p.count)).trim
                if action != .type && action != .note {arg=arg.clean}
                if action.targeted && arg.hasSuffix("按钮") && arg.count>2 {arg=String(arg.dropLast(2)).clean}
                if action.targeted && ["它","这个","这里","那个","刚才那个","一下它"].contains(arg) {arg="$last"}
                guard !arg.isEmpty else {continue}
                return [Step(action,arg)]
            }
        }
        return nil
    }
}

struct Hit {
    let label:String
    let rect:CGRect
    static func choose(_ query:String, in hits:[Hit]) throws -> Hit {
        let key=query.token
        guard !key.isEmpty else {throw Failure("请指明要找的文字。")}
        let exact=hits.filter{$0.label.token==key}
        let matches=exact.isEmpty ? hits.filter{$0.label.token.contains(key)} : exact
        guard !matches.isEmpty else {throw Failure("没找到「\(query)」。试试读屏，或描述按钮的位置。")}
        guard matches.count==1 else {throw Failure("屏幕上有 \(matches.count) 个「\(query)」，请说得更具体。")}
        return matches[0]
    }
}
