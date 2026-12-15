import AppKit

@MainActor func selfTest(_ s:Session) async {
    var count=0
    func check(_ value:Bool,_ name:String)throws {
        guard value else{throw Failure(name+" "+(s.failure ?? ""))}
        print("PASS",name);count+=1
    }
    func command(_ t:String)async throws{
        s.submit(t);await s.complete()
        try check(s.failure==nil,t)
    }
    do {
        try await Task.sleep(for:.milliseconds(500))
        try check(Commands.parse("请帮我打开备忘录然后按下⌘N再输入测试")==[Step(.open,"备忘录"),Step(.key,"⌘N"),Step(.type,"测试")],"sequence")
        try check(Commands.parse("输入稍后再来")==[Step(.type,"稍后再来")],"literal")
        try check(Step(.click,"发送").sensitive && Step(.key,"return").sensitive,"review")
        try check((try Keyboard.parse("⌘⇧S")).0==1,"shortcut")
        let duplicate=Hit(label:"同名",rect:.zero)
        try check((try? Hit.choose("同名",in:[duplicate,duplicate]))==nil,"ambiguous target")
        let initial=try s.album.capture()
        let hits=try await initial.recognize()
        print("OCR",hits.map{$0.label})
        print("PERMISSIONS",CGPreflightScreenCaptureAccess(),AXIsProcessTrusted())
        try check(try initial.location(500,500)==initial.area.center,"coordinates")
        try check((try? initial.location(-1,10))==nil,"invalid coordinates")
        try await command("圈出收藏")
        try check(s.marks.windows.count==1 && !s.album.favorite,"guide")
        try await command("点它")
        try check(s.album.favorite && s.marks.windows.isEmpty,"click changed state")
        let after=try s.album.capture()
        try check(!initial.matches(after,at:CGPoint(x:after.area.minX+426,y:after.area.minY+139)),"stale target")
        try await command("点击下一张然后收藏")
        try check(s.album.index==1 && s.album.favorites==Set([0,1]),"reobserve")
        try await command("点击取消收藏")
        try check(s.album.favorites==Set([0]),"remove")
        try await command("指向上一张")
        try await command("框出下一张")
        try await command("便签测试")
        try await command("把背景改成蓝色")
        try check(s.marks.windows.count==3,"overlay")
        try await command("清除标注")
        try check(s.marks.windows.isEmpty,"cleared")
        s.submit("等一下然后点击下一张")
        try await Task.sleep(for:.milliseconds(220))
        try await command("点击上一张")
        try await Task.sleep(for:.milliseconds(600))
        try check(s.album.index==0,"interrupt")
        s.submit("点击下一张")
        try await Task.sleep(for:.milliseconds(160));s.stop()
        try await Task.sleep(for:.milliseconds(650))
        try check(s.album.index==0,"stop")
        let review=Task{try await s.confirm("test")}
        try await Task.sleep(for:.milliseconds(90));s.stop()
        try check((try? await review.value)==nil,"stop pending approval")
        try check(try Connection.url("https://example.org/v1").absoluteString=="https://example.org/v1/responses","Responses base URL")
        try check((try? Connection.url("http://example.org/v1"))==nil,"reject plaintext")
        try check((try? Connection.url("https://example.org/v1?key=x"))==nil,"reject URL key")
        try check((try? Responses.text(Data(),401))==nil,"API 401")
        try check((try? Responses.text(Data(),429))==nil,"API 429")
        try check((try? Responses.text(Data(#"{"status":"incomplete","output_text":"partial"}"#.utf8),200))==nil,"incomplete response")
        var requests=0
        s.planner.transport={ request in
            requests+=1
            guard request.url==Connection.standard,request.value(forHTTPHeaderField:"Authorization")=="Bearer fixture",
                let body=request.httpBody,let obj=try JSONSerialization.jsonObject(with:body) as? [String:Any],
                obj["model"] as? String=="gpt-6.1-terra",obj["store"] as? Bool==false,
                let input=obj["input"] as? [[String:Any]],let content=input.first?["content"] as? [[String:Any]],
                let jpg=content.last?["image_url"] as? String,jpg.hasPrefix("data:image/jpeg;base64,/9j/"),
                let format=(obj["text"] as? [String:Any])?["format"] as? [String:Any],format["strict"] as? Bool==true else {throw Failure("invalid request")}
            let action=requests==1 ? #"{"action":"click","text":"下一张","x":700,"y":830,"endX":null,"endY":null}"# : #"{"action":"done","text":"已切换","x":null,"y":null,"endX":null,"endY":null}"#
            let output:[String:Any]=["type":"message","content":[["type":"output_text","text":action]]]
            return (try JSONSerialization.data(withJSONObject:["status":"completed","output":[["type":"reasoning"],output]]),200)
        }
        try await command("请展示紧随其后的那一幅风景")
        try check(requests==2 && s.album.index==1 && s.message=="已切换","Responses fixture image → click → observe → answer")
        s.planner.transport=nil
        s.stop();s.album.index=0;s.album.needsDisplay=true
        if CommandLine.arguments.contains("--model") {
            let f=try await s.frame()
            let t=Date()
            let action=try await s.planner.next(goal:"这张图片上是怎样的风景？请简洁描述。",history:[],steps:[],frame:f,hits:[],instructions:"",fast:false,practice:true)
            print("VISION",action,Date().timeIntervalSince(t))
            try check(action.action == .done && !action.text.isEmpty,"real model answer")
            let step=try await s.planner.next(goal:"请单击可以切换到后一张照片的按钮",history:[],steps:[],frame:f,hits:hits,instructions:"",fast:true,practice:true)
            print("VISION",step)
            try await s.run(step,proposed:f,seen:hits)
            try check(s.album.index==1,"real model click")
        }
        print("OK",count);s.stop();exit(0)
    }catch{print("FAIL",error.localizedDescription);s.stop();exit(1)}
}
