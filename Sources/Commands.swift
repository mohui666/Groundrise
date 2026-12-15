import Foundation

enum Verb: String, Codable, CaseIterable {
    case circle, arrow, box, note, clear, click, double, right, move, drag, type, key, scroll, done, style, guide
    var mutates: Bool { [.click,.double,.right,.move,.drag,.type,.key,.scroll].contains(self) }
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
    var items:[GuideItem]?
    var replace:Bool?
    init(_ action:Verb,_ text:String = "") { self.action=action; self.text=text }
    var summary:String {
        if action == .guide,let items {return "标注 "+items.map{$0.target.isEmpty ? $0.caption:$0.target}.joined(separator:"、")}
        return "\(action.name) \(text)".trim
    }
    /// User-visible progress is derived from the current operation. It should
    /// not repeat dictated or typed content, even when the model quotes it.
    var progress:String {
        switch action{
        case .guide:return (items?.count ?? 0)>1 ? "正在标出 \(items!.count) 处位置":"正在标出位置"
        case .clear:return "正在清除标注"
        case .click,.double,.right:return "正在点击控件"
        case .move:return "正在指示位置"
        case .drag:return "正在拖动"
        case .scroll:return "正在滚动页面"
        case .key:return "正在使用快捷键"
        case .type:return "正在输入文字"
        default:return "正在查看画面"
        }
    }
}

struct Hit {
    let label:String
    let rect:CGRect
    var inferred:Bool=false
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

extension Step {
    var validModelAction:Bool {
        guard text.count<=5000,
            [x,y,endX,endY].compactMap({$0}).allSatisfy({(0...1000).contains($0)}),
            (x==nil)==(y==nil),(endX==nil)==(endY==nil) else{return false}
        if action == .guide {return (1...6).contains(items?.count ?? 0) && items?.allSatisfy({$0.safe}) == true}
        if action == .drag {return (x != nil && endX != nil) || text.contains("到")}
        if action == .key {return (try? Keyboard.parse(text)) != nil}
        if action == .scroll {return ["up","down","left","right"].contains(text)}
        if [.type,.style,.note].contains(action){return !text.trim.isEmpty}
        return !action.targeted || !text.trim.isEmpty || x != nil
    }
}
