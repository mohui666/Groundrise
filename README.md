<p align="center">
  <img src="Docs/groundrise.svg" width="100%" alt="Groundrise — Talk to your screen. Watch it move.">
</p>

<h1 align="center">Groundrise</h1>

<p align="center"><strong>话还没说完，箭头已经指到了。</strong><br>
一个听得懂中文、看得见屏幕、能在 Mac 上动手的实时助手。</p>

<p align="center">
  <a href="#上手">安装</a>　·　
  <a href="#现场">实测时间线</a>　·　
  <a href="#控制">操作方式</a>　·　
  <a href="#原理">工作原理</a>　·　
  <a href="#验证">复现实验</a>　·　
  <a href="#隐私">隐私</a>
</p>

<p align="center"><code>macOS 15+</code>　<code>Apple Silicon</code>　<code>Swift + AppKit</code>　<code>OpenAI Realtime</code></p>

---

> **你**　“帮我找一下收藏在哪儿，先别点。顺便告诉我下一张怎么切。”
>
> **Groundrise**　在两个按钮旁边放上编号和说明，箭头指向控件，按钮仍然可以点。
>
> **你**　“点第二个。”
>
> **Groundrise**　核对刚才的位置，执行点击，再看一眼新画面。

在练习相册里试试这段对话。想看懂界面时，让它指给你看。想交给它做时，直接说下一步。中途改口、接手鼠标，或者连按两次 <kbd>Esc</kbd> 都可以。

## 现场

**11.93 秒的中文语音，37 次增量转写。第一组标注出现在第 5.20 秒。**

![语音活动开始后 5.20 秒出现第一组标注，此时合成音频仍在输入，13.19 秒收到最终转写](Docs/trace.svg)

这段波形来自一次真实的 Realtime 调用。我们把合成的普通话按原速送入练习相册，要求助手指出按钮并解释用途。屏幕上出现了两处标注，收藏状态没有改变。图中以首次语音活动为零点，竖线标出转写增量，重叠的事件共享同一位置。

| 另一轮练习相册实测 | 起止事件 | 单次记录 |
| --- | --- | ---: |
| 指出两个位置 | 服务端创建响应 → 本机完成标注 | **1.41 s** |
| 切换照片 | 服务端创建响应 → 本机执行点击 | **1.03 s** |
| 生成文字期间更换照片 | 创建响应 → 新帧回执 → 响应结束 | 8.40 → 8.46 → 9.00 s |
| 中途改口 | 取消旧响应 → 新请求得到回答 | 已通过 |

这些是开发期间两次不同运行的记录。标注和点击的计时不含建连、说话及此前画面上传的时间。回执说明服务端收到了新帧，无法据此判断正在生成的回答是否用了它。网络、界面复杂度和模型负载都会影响下一次体验。

## 上手

需要 Apple Silicon Mac、macOS 15 或更新版本、带 macOS SDK 的 Swift 工具链，以及能访问 Realtime 的 OpenAI API Key。应用只依赖系统框架。

```bash
git clone https://github.com/mohui666/Groundrise.git
cd Groundrise
Scripts/build.sh
Scripts/install.sh
export PATH="$HOME/.local/bin:$PATH"
groundrise setup
groundrise practice
```

密钥在终端里隐藏输入，保存在 macOS 登录钥匙串。先在练习相册里输入「用箭头指向收藏，暂时别点」。看到标注后，再试「现在点一下」。相册使用合成画面，不需要读取你的真实桌面，模型调用照常计费。

| 命令 | 用途 |
| --- | --- |
| `groundrise open` | 打开桌面浮窗 |
| `groundrise practice` | 进入内置练习相册 |
| `groundrise status` | 查看连接配置 |
| `groundrise test` | 连接 Realtime 和实时听写，测试时不共享画面和语音 |
| `groundrise connect` | 手动连接现有钥匙串配置 |
| `groundrise logout` | 从钥匙串移除配置 |

默认安装在 `~/Applications/Groundrise.app`，命令入口在 `~/.local/bin/groundrise`。如果新终端找不到命令，可以直接用绝对路径，或把 `~/.local/bin` 加入 `PATH`。

## 控制

| 你想做什么 | 在 Mac 上怎么做 |
| --- | --- |
| 唤起或收起 | <kbd>Control</kbd> + <kbd>Space</kbd>，冲突时可在设置里更换 |
| 切换语音和打字 | 点麦克风，或在浮窗中按 <kbd>⌘</kbd> + <kbd>D</kbd> |
| 打开设置 | <kbd>⌘</kbd> + <kbd>,</kbd>，或从 Dock 右键菜单进入 |
| 只共享一个窗口 | 在设置里选「共享范围」，保持目标窗口打开 |
| 切换鼠标 | 在设置里选择「独立指针」或「前台系统鼠标」 |
| 看更新速度 | 打开「显示屏幕更新与模型接收帧数」 |
| 立刻停止 | 点停止，或连按两次 <kbd>Esc</kbd> |

**默认使用独立指针。** Groundrise 优先用 macOS 辅助功能定位控件，再向指定进程派发输入。它自己画指针，不移动你的系统光标。窗口模式下，你可以去另一个应用继续工作。部分应用会自己要求前台焦点。目标窗口移走、最小化、关闭或无法核对焦点时，当前步骤可能暂停。

**需要时直接点击。** 切换到「前台系统鼠标」后，指针会实际移动，落点会有蓝色光圈。请保持目标窗口在前台。下次启动恢复独立指针。

**标注留在旁边。** 一次可以请求多处箭头、圆圈、框选和文字提示。布局会避开目标和其他提示卡，图层允许点击穿透。共享单个窗口时，标注限制在窗口范围内，切到别的应用时自动隐藏。旧位置失效时，助手会重新核对画面。

**让结果说话。** 浮窗显示当前操作和简短结果。语音转写供模型使用，不逐字铺在桌面上。当前版本以文字、指针和操作反馈为主，尚未实现连续语音播报。

## 原理

模型负责理解整句话。客户端只提供三件工具，打开应用、搜索、导航都由模型通过界面完成。

| 接口 | 能力 | 实现 |
| --- | --- | --- |
| `mouse` | 指向、单击、双击、右击、拖动、四向滚动 | [辅助功能](Sources/Accessibility.swift) · [定向事件](Sources/Input.swift) |
| `keyboard` | 输入 Unicode 文字和 Mac 快捷键 | [输入路由](Sources/Input.swift) |
| `screen_guide` | 一次标记 1–6 处位置，或清除标注 | [工具定义](Sources/Guide.swift) · [绘制](Sources/Canvas.swift) |

```mermaid
flowchart LR
    Mic["中文语音"] --> ASR["流式转写"]
    ASR --> RT["Realtime"]
    Text["文字指令"] --> RT
    Capture["ScreenCaptureKit"] --> Delta["变化检测与 JPEG 编码"]
    Delta --> RT
    RT --> Tools["鼠标 · 键盘 · 标注"]
    Tools --> Mac["Mac 窗口"]
    Mac --> Capture
    RT --> UI["浮窗里的简短回答"]
```

**说话时就能开始。** 麦克风和屏幕各走自己的数据流。转写还在增长时，模型可以提前指向、标注或滚动。点击、拖放和输入等动作等完整指令到达后再执行。新指令会取消旧响应，过期的工具调用会被丢弃。

**屏幕持续采集，画面按需上行。** 本地采集上限为 60 Hz。客户端过滤相似画面，以服务端回执调整 JPEG 尺寸和发送间隔。网络积压时优先保留新画面。模型收到的是一串变化帧，实际上传频率低于本地采集频率。

<details>
<summary><strong>展开技术参数</strong>　模型、音频、画面与响应策略</summary>

| 模块 | 当前实现 |
| --- | --- |
| 推理 | `gpt-realtime-2.1`，WebSocket，文字与流式工具参数 |
| 实时语音 | `gpt-live-transcribe` 增量转写，支持直接音频输入路径 |
| 音频格式 | 24 kHz，单声道，16-bit PCM |
| 本机采集 | ScreenCaptureKit，最高 60 Hz，队列深度 4，隐藏系统光标 |
| 画面上行 | 自适应 JPEG，初始长边上限 960 px，动态范围 544–1152 px，快速模式上限 832 px |
| 发送节奏 | 常规变化帧间隔 0.38–1.60 s，动作后可单独同步新画面 |
| 开销控制 | 可切换 `low` / `minimal`，最多保留 5 个已确认的图像项 |
| 定位 | 归一化坐标 0–1000，Vision 本地识别，辅助功能校验，执行前复核 |
| 生命周期 | 新任务打断旧响应，空闲连接按策略释放 |

追踪实现可从 [语音管线](Sources/Audio.swift)、[采集](Sources/Vision.swift)、[协议](Sources/Stream.swift) 和 [控制循环](Sources/Control.swift) 开始。

</details>

## 验证

```bash
Scripts/offline.sh
Scripts/test.sh
```

第一条只跑离线测试。第二条会编译应用，在练习相册里检查标注、控件定位、工具调用、打断与停止。

<details>
<summary><strong>真实窗口和在线测试</strong></summary>

```bash
Scripts/validate-local.sh --desktop --show-guides
Scripts/validate-local.sh --realtime
Scripts/validate-local.sh --voice /path/to/guide.wav
```

- `--desktop` 创建独立的 AppKit 测试窗口，检验定向输入、拖动、滚动、标注穿透和系统光标位移。测试期间请让窗口保持在前台。
- `--realtime` 向 OpenAI 发送合成相册画面，检查标注、点击后观察、响应期间收帧和取消。
- `--voice` 按原速发送一段 30 秒以内的单声道 WAV。内容应要求模型在练习相册里指出收藏按钮、解释用途并避免点击。测试会打印事件时间和是否提前动作。请使用合成音频。

在线测试需要配置 Key，会产生 API 用量。测试源码见 [Checks](Sources/Check.swift) 和 [Validation](Tests/Validation.swift)。

</details>

## 隐私

- 桌面模式需要屏幕录制权限。操作其他应用还需要辅助功能权限。语音模式需要麦克风，本机听写另需语音识别权限。
- 实时语音会发送音频。选择本机听写后，语音在 Mac 上转换为文字。两种模式下，指令、必要的会话上下文、偏好、共享画面和从中识别出的可见文字坐标均会传到 OpenAI。
- 选择单个窗口可以缩小共享范围。该窗口中的通知、标签栏、网页和账号信息仍可能出现在画面中。请在接触敏感内容前停止共享。
- 客户端默认直接执行。识别到密码框或验证码输入时会交给你处理。自绘控件可能无法识别，重要操作请留意实际画面。停止只能阻止后续动作。
- 原生应用采用本地签名，重签、移动或更新权限组件后，macOS 可能要求重新授权。

---

<p align="center">
  <strong>Groundrise</strong> · 独立开发的 macOS 实验项目<br>
  灵感来自 <a href="https://openai.com/index/meet-skydive/">OpenAI Skydive</a>　·　
  <a href="https://github.com/mohui666/Groundrise/issues">报告问题</a>　·　
  <a href="Sources">阅读源码</a>
</p>
