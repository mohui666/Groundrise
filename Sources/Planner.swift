import Foundation

/// Realtime plans the task. The native side validates only the arguments of
/// the requested input device. Annotation calls have their own narrow schema.
enum InputTools {
    static let pointer:[Verb]=[.click,.double,.right,.move,.drag,.scroll]
    static let keyboard:[Verb]=[.type,.key]
    static func accepts(_ name:String,_ step:Step)->Bool{
        guard step.validModelAction,step.items==nil,step.replace==nil else{return false}
        switch name{
        case "mouse":return pointer.contains(step.action)
        case "keyboard":return keyboard.contains(step.action) && step.x==nil && step.endX==nil
        default:return false
        }
    }
}
