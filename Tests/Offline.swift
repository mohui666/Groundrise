import Foundation
import AppKit
import AVFoundation

// No NSApplication, windows, event posting, keychain reads, microphone or network.
@main struct Offline {
    @MainActor static func main()async throws {
        var checks=0
        func expect(_ ok:Bool,_ name:String)throws{
            guard ok else{throw Failure("FAILED \(name)")}
            checks+=1
        }
        for size in [CGSize(width:1024,height:768),CGSize(width:1470,height:920)] {
            let screen=CGRect(x:-100,y:20,width:size.width,height:size.height)
            for x in [0.0,0.5,1.0] {for y in [0.0,0.5,1.0] {
                let target=CGRect(x:screen.minX+(size.width-62)*x,y:screen.minY+(size.height-23)*y,width:62,height:23)
                let layout=GuideLayout.layout(for:target,size:CGSize(width:234,height:83),area:screen,avoid:[])
                try expect(screen.contains(layout.card) && !layout.card.intersects(layout.target),"guide inside display")
            }}
        }
        let guide=GuideItem(shape:.arrow,target:"目标一",caption:"先选中这个项目",x:870,y:60)
        let note=GuideItem(shape:.note,target:"",caption:"第二处提示",x:nil,y:nil)
        let args=String(decoding:try JSONEncoder().encode(GuideRequest(items:[guide,note],replace:true)),as:UTF8.self)
        let call:Packet=["type":"function_call","name":"screen_guide","call_id":"x","arguments":args]
        let answer:Packet=["status":"completed","output":[call]]
        try expect(try Realtime.parse(answer,partial:"").action.items?.count==2,"multiple annotations")
        try expect((try? Realtime.parse(["status":"cancelled","output":[call]],partial:""))==nil,"cancelled action")
        try expect(!GuideItem(shape:.click,target:"x",caption:"",x:1,y:2).safe,"guide cannot mutate")
        try expect(!GuideItem(shape:.arrow,target:"x",caption:"",x:1120,y:2).safe,"invalid coordinates")
        try expect(Safety.needsReview(Step(.click,"发送"),matched:nil,inApp:nil,model:true),"review")
        let rt=Realtime()
        var sent=[Packet]()
        rt.wire.simulated={p in
            sent.append(p)
            if p["type"] as? String=="session.update" {rt.wire.onPacket?(StreamEvent(["type":"session.updated"]))}
        }
        try await rt.start(Connection(endpoint:Connection.standard,model:Connection.terra,key:"fixture"),instructions:"",fast:false)
        try expect(rt.ready,"realtime open")
        var partial=""
        rt.onDelta={partial=$0}
        func event(_ obj:Packet){rt.wire.onPacket?(StreamEvent(obj))}
        func response(_ id:String)->Task<RTResult,Error>{
            Task{@MainActor in try await rt.beginTurn(id)}
        }
        let a=response("a")
        while rt.state != .responding {await Task.yield()}
        event(["type":"response.created","response":["id":"A"]])
        event(["type":"response.output_text.delta","response_id":"A","delta":"提示"])
        try expect(partial=="提示","live delta")
        rt.interrupt()
        event(["type":"response.done","response":["id":"A","status":"completed","output":[call]] as Packet])
        try expect((try? await a.value)==nil,"reject late action")
        let b=response("b")
        while rt.state != .responding {await Task.yield()}
        event(["type":"response.created","response":["id":"B"]])
        event(["type":"response.output_text.delta","response_id":"A","delta":"旧回答"])
        try expect(partial=="提示","ignore previous turn")
        event(["type":"response.done","response":["id":"B","status":"completed","output":[call]] as Packet])
        try expect(try await b.value.action.action == .guide,"new action")
        rt.finishAction("ok")
        try expect(sent.contains{($0["item"] as? Packet)?["type"] as? String=="function_call_output"},"tool result")
        rt.close()
        let stream=SpeechStream()
        var chunks=[String]()
        stream.onPartial={chunks.append($0)}
        for text in ["打开","一份","笔记"] {stream.handle(StreamEvent(["type":"conversation.item.input_audio_transcription.delta","item_id":"abc","delta":text]))}
        try expect(chunks==["打开","打开一份","打开一份笔记"],"transcript before commit")
        var final=""
        stream.onFinal={final=$0}
        stream.handle(StreamEvent(["type":"conversation.item.input_audio_transcription.completed","item_id":"abc","transcript":"打开一份笔记"]))
        try expect(final==chunks.last,"transcription end")
        let audio=AVAudioFormat(standardFormatWithSampleRate:48000,channels:1)!
        let bridge=try AudioFormatBridge(audio)
        let empty=AVAudioPCMBuffer(pcmFormat:audio,frameCapacity:4800)!
        empty.frameLength=4800
        empty.floatChannelData![0].initialize(repeating:0,count:4800)
        try expect(bridge.pcm(empty).map{(4600...4900).contains($0.0.count) && $0.1==0} ?? false,"PCM conversion")
        print("OK \(checks) offline checks")
    }
}
