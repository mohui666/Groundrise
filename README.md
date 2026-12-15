# Groundrise

独立的 Apple Silicon Mac 桌面助手。默认通过一个 Responses API 使用 GPT-6.1 Terra，语音使用 macOS 本机中文听写。应用不依赖 ChatGPT 或 Codex 客户端。

## 开始使用

```sh
groundrise setup && groundrise open
```

也可双击 [配置Terra.command](配置Terra.command)。在终端的隐藏输入提示中粘贴密钥并回车。直接回车取消。程序先发一个短文本测试，成功后才把接口地址、模型名和密钥存入 macOS 登录钥匙串。测试和模型推理可能产生 API 费用。不要把 Key 作为参数或写进脚本。

| 命令 | 用途 |
| --- | --- |
| `groundrise open` | 启动应用或唤起浮窗 |
| `groundrise status` | 查看接口与模型，不显示密钥 |
| `groundrise test` | 用短文本测试模型访问 |
| `groundrise logout` | 删除本机钥匙串中的配置，不撤销服务端密钥 |
| `groundrise setup --url https://example.org/v1 --model gpt-6.1-terra` | 配置兼容 Responses、图像输入、reasoning 和严格 JSON Schema 的 HTTPS 接口 |

使用第三方接口时，先确认你信任该地址。它会收到你输入的密钥和视觉任务的画面。默认地址为 `https://api.openai.com/v1/responses`。请求设置 `store: false`，服务端的数据处理仍取决于接口提供方。语音在本机转写。视觉任务按步骤发送所选显示器画面、指令、部分会话历史和自定义偏好。可识别的直接指令优先本地处理，找不到目标时可能转交视觉模型。请先隐藏敏感内容。

## 操作

按 Control + 空格显示或收起，在顶部输入指令。若快捷键冲突，可从 Dock 右键菜单打开设置。允许屏幕录制用于看屏，辅助功能用于桌面输入，语音模式另需麦克风及语音识别。macOS 要求时退出并重开。自编译版本使用临时签名，重新编译后可能要重新授权。

- 输入「打开计算器」「圈出文件」「点它」「按下 ⌘F」「输入物联网」「向下滚动」或「清除标注」。也可以问「这一页讲了什么，给我一个例子」。
- 麦克风按钮和浮窗内的 ⌘D 切换语音。新指令可打断旧任务，连按两次 Esc 或点停止结束。人工移动鼠标会暂停执行，停下后可能恢复。停止无法撤回已发生的操作。
- 在设置中打开练习相册，可在不授予桌面权限的情况下试「圈出收藏」「点它」「点击下一张」。对练习画面使用模型仍会调用已配置的接口。

## 实现与验证

使用 Xcode 的 Swift 工具链，目标为 macOS 15+ arm64。仓库不需要外部包。运行 `Scripts/test.sh` 编译并执行本地测试，`Scripts/install.sh` 安装已编译的应用和命令行。可选的 `Scripts/test.sh --model` 会调用两次已配置的 API 并发送练习画面。

本机通过 35 项检查，覆盖指令解析、Vision 识别、练习按钮状态变化、标注、停止、打断和模拟 Responses 循环。练习相册有已知按钮位置作为识别补充。实际桌面跨应用、真实麦克风、真实 Key 和全局接管仍需在授权后测试。

本项目参考 [Skydive 官方介绍](https://openai.com/index/meet-skydive/) 和 [操作说明](https://help.openai.com/en/articles/20001745-using-skydive-on-your-mac)。与原版仍有差异。当前版本在任务中持续采集本地画面，向 [Terra](https://developers.openai.com/api/docs/models/gpt-6.1-terra) 逐步发送静帧及文字。没有原生音视频联合推理。部分明确的分句可提前执行，复杂指令等待转写。模型提出的桌面操作逐步确认，每个模型任务最多 16 步。浮窗、光标、简单图形、模型速度选项和本地反馈保存为独立实现，未做原版逐帧等效验证。
