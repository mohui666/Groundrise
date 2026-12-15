import AVFoundation
import Speech
import Foundation

func tapMicrophone(_ node:AVAudioInputNode,_ format:AVAudioFormat,deliver:@escaping AVAudioNodeTapBlock)throws {
    guard format.sampleRate>0,format.channelCount>0 else {throw Failure("麦克风不可用，请检查输入设备。")}
    let frames=AVAudioFrameCount(format.sampleRate/10)
    #if compiler(>=6.4)
    if #available(macOS 27,*) {
        try node.__installTap(onBus:0,bufferSize:frames,format:format,error:(),block:deliver)
    } else {
        node.installTap(onBus:0,bufferSize:frames,format:format,block:deliver)
    }
    #else
    node.installTap(onBus:0,bufferSize:frames,format:format,block:deliver)
    #endif
}

final class AudioFormatBridge:@unchecked Sendable {
    let out:AVAudioFormat
    let converter:AVAudioConverter
    private var fractionalFrames=0.0
    init(_ source:AVAudioFormat)throws {
        guard let target=AVAudioFormat(commonFormat:.pcmFormatInt16,sampleRate:24000,channels:1,interleaved:false),
            let converter=AVAudioConverter(from:source,to:target) else {throw Failure("无法将麦克风转换为 24 kHz。")}
        out=target;self.converter=converter
        converter.primeMethod = .none
    }
    func pcm(_ buffer:AVAudioPCMBuffer)->(Data,Float)?{
        // Asking for more frames than this tap contains makes the converter
        // wait for the next tap and delays speech onset. Carry 44.1 kHz fractions.
        guard buffer.frameLength>0 else{return nil}
        let exact=Double(buffer.frameLength)*out.sampleRate/buffer.format.sampleRate+fractionalFrames
        let frames=AVAudioFrameCount(exact)
        fractionalFrames=exact-Double(frames)
        guard let target=AVAudioPCMBuffer(pcmFormat:out,frameCapacity:frames) else{return nil}
        var consumed=false
        var error:NSError?
        let state=converter.convert(to:target,error:&error){_,status in
            if consumed {status.pointee = .noDataNow;return nil}
            consumed=true;status.pointee = .haveData;return buffer
        }
        guard error==nil,state != .error,let ch=target.int16ChannelData?[0],target.frameLength>0 else{return nil}
        let n=Int(target.frameLength)
        var power:Float=0
        for i in 0..<n {let x=Float(ch[i])/32768;power+=x*x}
        return (Data(bytes:ch,count:n*2),sqrt(power/Float(n)))
    }
}

// A single engine supplies both streamed PCM and the optional on-device fast path.
// Audio is never written to disk. Local speech is only an accelerator; the remote
// session works even if the system transcription permission is off.
@MainActor final class LiveMicrophone {
    private var engine:AVAudioEngine?
    private var epoch=0
    private var recognition:SFSpeechRecognitionTask?
    private var mirror:Mirror?
    private var monitor:NSObjectProtocol?
    var onPCM:((Data,Float)->Void)?
    var onPartial:((String)->Void)?
    var onError:((String)->Void)?
    private final class Mirror:@unchecked Sendable {
        private let lock=NSLock()
        private var request:SFSpeechAudioBufferRecognitionRequest?
        func set(_ next:SFSpeechAudioBufferRecognitionRequest?){
            let old=lock.withLock{let old=request;request=next;return old}
            old?.endAudio()
        }
        func append(_ b:AVAudioPCMBuffer){lock.withLock{request?.append(b)}}
    }
    private var localTurn=0
    private var recognizer:SFSpeechRecognizer?
    var running:Bool{engine?.isRunning==true}
    func stop(){
        epoch+=1;localTurn+=1
        if let monitor{NotificationCenter.default.removeObserver(monitor);self.monitor=nil}
        engine?.stop();engine?.inputNode.removeTap(onBus:0);engine=nil
        mirror?.set(nil);mirror=nil;recognition?.cancel();recognition=nil;recognizer=nil
    }
    func start()async throws{
        stop()
        let id=epoch
        let permitted=await AVCaptureDevice.requestAccess(for:.audio)
        guard permitted else {throw Failure("请在系统设置里允许 Groundrise 使用麦克风。")}
        try Task.checkCancellation()
        guard epoch==id else{throw CancellationError()}
        let e=AVAudioEngine(),node=e.inputNode
        let format=node.outputFormat(forBus:0)
        guard format.channelCount>0,format.sampleRate>0 else{throw Failure("没有可用的麦克风。")}
        let bridge=try AudioFormatBridge(format)
        let mirror=Mirror();self.mirror=mirror
        if SFSpeechRecognizer.authorizationStatus() == .authorized,let rec=SFSpeechRecognizer(locale:Locale(identifier:"zh-CN")),rec.supportsOnDeviceRecognition,rec.isAvailable {
            recognizer=rec;startLocalTurn()
        }
        engine=e
        do {try tapMicrophone(node,format){[weak self] buffer,_ in
            mirror.append(buffer)
            guard let (data,rms)=bridge.pcm(buffer) else{return}
            Task{@MainActor [weak self] in
                guard let self,self.epoch==id else{return}
                self.onPCM?(data,rms)
            }
        }} catch {stop();throw error}
        monitor=NotificationCenter.default.addObserver(forName:.AVAudioEngineConfigurationChange,object:e,queue:.main){[weak self] _ in
            Task{@MainActor in
                guard let self,self.epoch==id else{return}
                self.stop();self.onError?("声音输入设备变化，已停止聆听。请重新点击麦克风。")
            }
        }
        do {try e.start()}catch{stop();throw error}
    }
    func startLocalTurn(){
        guard let recognizer,let mirror else{return}
        localTurn+=1;let turn=localTurn
        recognition?.cancel()
        let req=SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults=true
        req.requiresOnDeviceRecognition=true
        req.contextualStrings=["打开计算器","打开备忘录","圈出来","点击","取消","停止","下一张","上一张","Groundrise"]
        mirror.set(req)
        recognition=recognizer.recognitionTask(with:req){[weak self] result,_ in
            guard let result else{return}
            let text=result.bestTranscription.formattedString
            Task{@MainActor in
                guard let self, self.localTurn==turn,!text.isEmpty else{return}
                self.onPartial?(text)
            }
        }
    }
}


// Streaming transcription and screen inference have independent sockets. Audio
// samples are sent once. The visual model can start before a transcript commits.
@MainActor final class SpeechStream {
    private let socket=Wire()
    private var generation=0
    private var fragments=[String:String]()
    private var order=[String]()
    private var delivered=Set<String>()
    private var waiter:CheckedContinuation<Void,Error>?
    private var timeout:Task<Void,Never>?
    private(set) var active=false
    private(set) var bytes=0
    private(set) var partialCount=0
    var onPartial:((String)->Void)?
    var onFinal:((String)->Void)?
    var onError:((String)->Void)?
    var onTrace:((String)->Void)?
    private var noiseFloor:Float=0.0015
    private var quiet=0.0
    private var speech=0.0
    private var silence=0.0
    private var currentBytes=0
    private var heard=false
    var onActivity:(()->Void)?
    init(){
        socket.onPacket={ [weak self] in self?.handle($0) }
        socket.onFailure={ [weak self] in self?.fail($0) }
    }
    func start(_ c:Connection)async throws {
        stop()
        let g=generation
        try socket.connect(c,realtime:true,transcription:true)
        let input:Packet=["format":["type":"audio/pcm","rate":24000] as Packet,"transcription":["model":Connection.transcriptionModel],"turn_detection":NSNull()]
        let request:Packet=["type":"session.update","session":["type":"transcription","audio":["input":input]] as Packet]
        timeout=Task{[weak self] in
            try? await Task.sleep(for:.seconds(14))
            guard !Task.isCancelled,let self,self.generation==g else{return}
            self.fail("实时听写连接超时。")
        }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation{(cont:CheckedContinuation<Void,Error>) in
                waiter=cont;socket.send(request)
            }
        }onCancel:{Task{@MainActor [weak self] in if self?.generation==g {self?.stop()}}}
        try Task.checkCancellation()
    }
    func append(_ data:Data,rms:Float){
        guard active,!data.isEmpty else{return}
        let duration=Double(data.count)/48000
        bytes+=data.count;currentBytes+=data.count
        socket.send(["type":"input_audio_buffer.append","audio":data.base64EncodedString()],group:"audio")
        let threshold=max(0.005,min(noiseFloor*3.7,0.045))
        if rms>threshold {
            quiet=0;speech+=duration;silence=0
            if !heard && speech>=0.09 {heard=true;onActivity?()}
        } else {
            noiseFloor=0.96*noiseFloor+0.04*rms
            quiet+=duration;silence+=duration
            if !heard {speech=0}
        }
        // This only flushes the transcription buffer. It never gates an action.
        if (heard && quiet>0.53) || currentBytes>48000*24 {flush()}
        else if !heard && silence>8 {
            socket.send(["type":"input_audio_buffer.clear"])
            silence=0;currentBytes=0
        }
    }
    func flush(){
        guard active,currentBytes>=4800 else{return}
        socket.send(["type":"input_audio_buffer.commit"])
        onTrace?("speech.commit")
        currentBytes=0;quiet=0;speech=0;silence=0;heard=false
    }
    func handle(_ event:StreamEvent){
        let p=event.body
        let id=p["item_id"] as? String ?? ""
        if !event.type.hasSuffix(".delta") {onTrace?("speech."+event.type)}
        switch event.type {
        case "session.updated","transcription_session.updated":
            timeout?.cancel();active=true
            let waiter=self.waiter;self.waiter=nil;waiter?.resume()
        case "conversation.item.input_audio_transcription.delta":
            guard !delivered.contains(id),let delta=p["delta"] as? String else{return}
            if !order.contains(id){order.append(id)}
            fragments[id,default:""]+=delta
            partialCount+=1
            if order.last==id,let text=fragments[id],!text.trim.isEmpty {onPartial?(text)}
        case "input_audio_buffer.committed":
            if !order.contains(id){order.append(id)}
        case "conversation.item.input_audio_transcription.completed":
            guard !delivered.contains(id) else{return}
            let full=p["transcript"] as? String ?? fragments[id] ?? ""
            delivered.insert(id);fragments[id]=nil
            if order.isEmpty || order.last==id{onFinal?(full.trim)}
            if order.count>24{let old=order.removeFirst();delivered.remove(old);fragments[old]=nil}
        case "conversation.item.input_audio_transcription.failed","error":
            if event.code != "input_audio_buffer_commit_empty" {fail(event.summary)}
        default:break
        }
    }
    private func fail(_ msg:String){
        let wasActive=active
        stop(Failure(msg))
        if wasActive {onError?(msg)}
    }
    func stop(_ error:Error=CancellationError()){
        generation+=1;active=false;timeout?.cancel();socket.close()
        let continuation=waiter;waiter=nil;continuation?.resume(throwing:error)
        quiet=0;silence=0;speech=0;heard=false;currentBytes=0
        fragments=[:];order=[];delivered=[]
    }
}
