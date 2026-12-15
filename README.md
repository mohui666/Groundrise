<p align="center">
  <img src="Docs/groundrise.svg" width="100%" alt="Groundrise — Talk to your screen. Watch it move.">
</p>

<h1 align="center">话还没说完，箭头已经到了。</h1>

<p align="center">
  用中文告诉它你要做什么。它看着你共享的窗口，能在按钮旁边解释，也能直接点下去。<br>
  A voice-driven desktop assistant in Rust. Speak, point, act.
</p>

<p align="center">
  <a href="https://github.com/mohui666/Groundrise/releases/latest"><strong>下载 Groundrise</strong></a>　·　
  <a href="#第一次使用">第一次使用</a>　·　
  <a href="#现场">实测记录</a>　·　
  <a href="#工作原理">工作原理</a>　·　
  <a href="#开发">从源码构建</a>
</p>

<p align="center"><a href="#语言构成"><code>v0.4.0 · Rust 83.58%</code></a>　<code>macOS</code>　<code>Windows</code>　<code>Linux · X11</code>　<code>OpenAI Realtime</code></p>

<p align="center">
  <img src="Docs/motion.gif" width="790" alt="点一下日出，输入框收成一枚图标。再点展开，动画中途可以反向。">
</p>

> **你**　“下一张和收藏在哪？指给我看，先别点。”
>
> **Groundrise**　两条带编号的箭头落在按钮边缘，旁边各有一句说明。
>
> **你**　“点第一个。”

<p align="center"><img src="Docs/guide.png" width="820" alt="Groundrise 在内置相册中为下一张和收藏标出两处位置，说明卡片留在控件旁边。"></p>

**从一句话到一次点击，中间不用切应用。** 想自己操作，直接穿过标注点原来的按钮。想交给助手，接着说“就这里”。切到别的窗口时，绑定窗口的标注会跟着隐去。打开应用、找项目、读 PR，全由模型根据眼前的界面决定下一步。

## 第一次使用

从 [Releases](https://github.com/mohui666/Groundrise/releases/latest) 选择对应的包。所有安装包都不带 API Key。

| 设备 | 启动方式 | 验证范围 |
| --- | --- | --- |
| [**macOS 15+**](https://github.com/mohui666/Groundrise/releases/download/v0.4.0/Groundrise-v0.4.0-macOS-universal.zip) · Apple Silicon / Intel | 解压后双击 `安装Groundrise.command`，也可以单独使用 `Groundrise.app` | Apple Silicon 实机。Intel 切片在 Rosetta 下启动 |
| [**Windows x64**](https://github.com/mohui666/Groundrise/releases/download/v0.4.0/Groundrise-v0.4.0-Windows-x64.zip) | 解压整个目录，双击 `groundrise.exe`。把 `groundrise-link.exe` 留在旁边 | 预览版。在 Ubuntu 的 Wine 9.0 下通过窗口、截图和输入测试，原生 Windows 待验证 |
| Linux [**ARM64**](https://github.com/mohui666/Groundrise/releases/download/v0.4.0/Groundrise-v0.4.0-Linux-arm64.tar.gz) / [**x86_64**](https://github.com/mohui666/Groundrise/releases/download/v0.4.0/Groundrise-v0.4.0-Linux-x86_64.tar.gz) | 解压后运行 `./groundrise`，同目录保留 `groundrise-link` | 预览版。Ubuntu 24.04，桌面控制使用 X11。Wayland 可试用相册 |

Mac 下载包使用本地签名，未经 Apple 公证。设置中的权限页可以检查屏幕录制、辅助功能和麦克风。安装脚本会把应用放进 `~/Applications`，保留上一版和已配对的连接组件。升级后系统可能要求重新授权。遇到开关已打开但仍无法操作的情况，请看 [Mac 权限修复](#mac-权限修复)。

1. **打开设置 → 连接**。粘贴自己的 OpenAI API Key，点「验证并保存」。连接测试只建立两个会话，不发送画面或录音。
2. **打开练习相册**。输入上面的第一句话。相册只共享内置图片，模型调用正常计费。
3. **试一次语音**。点麦克风，说“请指一下收藏在哪里，先别点”。想继续就说“现在点它”。
4. **回到桌面**。在「操作」里选一个窗口，或共享整个主显示器。第一次建议选一个没有敏感内容的窗口。

<details>
<summary><strong>查看 Mac 设置窗口</strong></summary>

<p align="center"><img src="Docs/settings.png" width="512" alt="设置里的连接页，可测试、验证保存、移除 API Key 或直接进入练习相册。"></p>

Windows 和 Linux 的设置入口位于浮窗右侧的齿轮。Linux 需要系统密钥环和 `libsecret-tools`。桌面标注需要支持透明窗口的合成器，练习相册提供窗口内标注。

</details>

### Mac 权限修复

**系统开关已经打开，Groundrise 却仍显示「允许…」？** 本地签名可能随版本改变，macOS 里的旧授权仍然指向上一次安装。[Apple 对本地签名的说明](https://developer.apple.com/forums/thread/751658)

1. 按 <kbd>⌘</kbd> + <kbd>Q</kbd> 退出 Groundrise。重新授权时选中平时使用的那一份 App。用安装脚本安装时，请认准 `~/Applications/Groundrise.app`。
2. 在「系统设置 → 隐私与安全性」中，只从失效的列表移除旧的 Groundrise 条目。对应列表是「录屏与系统录音」和「辅助功能」，部分系统把后者叫作「设备控制和数据访问」。
3. 点列表里的「+」，按 <kbd>⇧</kbd> + <kbd>⌘</kbd> + <kbd>G</kbd>，输入上面的应用路径。选择当前 App 并开启开关。按系统提示退出并重新打开。
4. 在 Groundrise 的「设置 → 权限」页确认两处都显示「已允许」。选择一个无敏感内容的窗口试一次读屏和点击。练习相册不需要这两项授权。

<details>
<summary>用命令行清理旧记录</summary>

从当前源码安装后，可以在第 2 步运行 `~/.local/bin/groundrise repair-permissions`。v0.4.0 压缩包里的启动脚本还没有这个命令，已安装该版本的用户可以直接在新版仓库根目录运行 `Scripts/groundrise repair-permissions`，无需替换 App。

默认处理以上两项。只修一项时，追加 `screen` 或 `accessibility`。手动确认后，脚本用 [macOS 的 tccutil](https://developer.apple.com/documentation/xcode/resetting-access-to-protected-resources-in-macos) 清理 Groundrise 的对应授权记录，并打开设置。请在系统里重新授权。麦克风、钥匙串和其他应用不受影响。

</details>

## 控制

| 动作 | 怎么做 |
| --- | --- |
| 展开、收起 | 点日出图标，或按 <kbd>Ctrl</kbd> + <kbd>Space</kbd>。Mac 可以在设置里改快捷键 |
| 移动浮窗 | 拖动日出图标，松手后贴到顶部的左侧、中间或右侧 |
| 说话、改口 | 点麦克风，Mac 浮窗也支持 <kbd>⌘</kbd> + <kbd>D</kbd>。语音转写留给模型，浮窗只显示动作摘要与结果 |
| 打开设置 | 点齿轮。Mac 还可以按 <kbd>⌘</kbd> + <kbd>,</kbd> 或使用 Dock 菜单 |
| 标记屏幕 | 说“给这两处画箭头”“圈一下搜索框”或“清掉标注” |
| 立刻停止 | 点停止按钮，或连按两次 <kbd>Esc</kbd>。已经完成的点击不会撤销 |

**默认使用独立指针。** 它把动作发给选中的窗口，尽量让你的鼠标留在手边。部分浏览器、游戏、管理员窗口或自绘控件需要前台焦点。此时可以手动选「系统鼠标」，让它移动真实指针。下次启动恢复独立指针。

**输入框会收起来，操作状态留在旁边。** 手动收起会停止当前会话。动画用同一个弹簧计算位置与速度，中途再点就从当前位置返回。Mac 跟随系统的减少动态效果设置。

## 现场

**一句 11.93 秒的普通话，听到 5.21 秒时，箭头已经指向了收藏。** 这次 Mac 安装版测试收到了 37 次转写增量。标注停在按钮旁边，照片没有被收藏。

| 测试 | 实际看到了什么 |
| --- | --- |
| 实时中文语音 | 从首块音频到首次标注，v0.4.0 安装版用时 5.212 秒，这次没有重连 |
| 连续两句语音 | 另一次录制中，4.272 秒出现收藏说明。第二句要求换一张照片，20.351 秒时切换到第 2 张。全程收到 4 次画面回执，收藏未改变 |
| 两条文字指令 | 两处说明都避开了目标，随后切到第 2 张。模型侧累计确认 3 帧，重连 0 次 |
| Mac 浮窗 | 在练习相册里改问「上一张」和「收藏」，再让模型点「上一张」。从第 1 张回到第 3 张，收起再展开仍在第 3 张 |
| Mac 真实读屏与点击 | 修复旧授权后重启安装版。只共享独立测试窗口，指令没有给出水果名。Realtime 读到随机显示的「葡萄」，填对输入框并单击一次「检验左键」，目标窗口独立确认了文字匹配和单击 |
| Mac 后台窗口 | 在非前台 AppKit 窗口中输入中文、全选替换、单击、双击、右键、滚动和拖动。8 组操作后系统光标位置相同 |
| Windows 兼容层 | Ubuntu 24.04 上的 Wine 9.0 / Xvfb 读到 364 × 177 窗口内的黑白分区。中文、方向键、单击、双击、右键、滚轮和拖动均有回执，系统光标位置未变 |
| Linux X11 | 在独立 Xvfb 桌面验证定向输入、真实指针模式、窗口捕获与标注点击穿透。ARM64 安装包还使用临时密钥环验证了配置状态和移除操作 |

这些是单次实测，网络、页面和模型负载都会改变实际延迟。相册测试用合成语音和内置图片，提前建立连接，沿用升级前已配对的 Mac 连接组件。全新安装包仅含 Rust 连接组件。两句语音测试使用相同模型和练习相册，记录界面事件后按原时间重绘。上面的动图和截图由 macOS 界面渲染器生成。

**想看它真的操作浏览器？** [观看 43 秒连续录屏](https://github.com/mohui666/Groundrise/releases/download/v0.3.0/Groundrise-Demo.mp4) · 在 GitHub Trending 找到榜首项目，打开一条未合并的 PR，再把摘要标在标题旁。这段视频录于 v0.3.0，保留了当时的界面。

<details>
<summary>展开上一版的语音时间线</summary>

![v0.3 的一次独立测量，从首次语音活动到第一组标注为 5.20 秒](Docs/trace.svg)

这张图从首次语音活动开始计时，和上面的新记录采用不同起点。

</details>

## 工作原理

```text
 Voice ── 24 kHz PCM ── Live transcription ─┐
 Text  ─────────────────────────────────────┤
                                            ▼
 Scene ── Latest frame + OCR ──────── OpenAI Realtime
   ▲                                        │
   └──── Observe ◀── Mouse · Keys · Guide ──┘
```

| 提供给模型的工具 | 能做什么 |
| --- | --- |
| `mouse` | 移动、单击、双击、右键、拖动、滚动 |
| `keyboard` | 输入文字、按键、组合键 |
| `screen_guide` | 箭头、圈选、框选、编号说明、文字提示和清除 |

模型看不到启动程序、执行脚本、读文件或访问浏览器内部数据的专用工具。它可以通过屏幕和键鼠操作已打开的应用。客户端对声音和图像分别做流量控制。

- **声音**　`gpt-live-transcribe` 接收连续音频。部分话语可以先触发定位、移动和标注，点击、输入等动作等完整意图确认后执行。Mac 也能用本机听写。当前反馈以指针、文字和动作呈现，尚无连续语音播报。
- **画面**　Mac 通过 ScreenCaptureKit 请求最高每秒 60 帧的本机采集。处理线程保留最新画面，按变化和网络回执调整 JPEG 尺寸与发送时机。模型收到的是连续更新的图片，实际上传频率通常低得多。
- **响应**　`gpt-realtime-2.1` 在 WebSocket 上逐步返回文字和工具参数。旧请求取消后，迟到的结果无法重新执行原动作。画面回执过慢时会降低分辨率、刷新或重连。
- **标注**　文字定位和模型坐标共同决定落点。布局会为目标、相邻控件和已有卡片留空间。窗口只移动时转换坐标，缩放改变布局时再观察。

## 隐私

密钥由本机连接组件写入 macOS 钥匙串、Windows 凭据管理器或 Linux Secret Service。普通偏好与密钥分开存储。更新密钥时先验证，验证通过才替换。

桌面模式会把所选范围的画面、识别出的文字和指令发给 OpenAI。实时语音会发送麦克风音频，本机听写模式发送识别文本。应用无法识别所有敏感内容，输密码、验证码或处理私人资料前请先停止共享。模型可能点错，重要操作留意实际界面。

## 语言构成

[GitHub Linguist](https://github.com/github-linguist/linguist) 9.8.2 按源码字节统计。v0.4.0 的实时会话、屏幕采集、语音、交互和跨平台界面都由 Rust 实现。8 个 Swift 文件中，7 个用于 [Mac 原生界面](ui/macos)，1 个提供[测试窗口](ui/fixtures/TestWindow.swift)。

| 版本 | Rust | Swift | Shell | C |
| --- | ---: | ---: | ---: | ---: |
| [v0.4.0](https://github.com/mohui666/Groundrise/tree/01a372db0d947b6ccae60e8ec516d1524c753fb9) | **83.58%** | 14.97% | 1.39% | 0.06% |
| [v0.3.0](https://github.com/mohui666/Groundrise/tree/v0.3.0) | 0% | 98.24% | 1.61% | 0.15% |

<details>
<summary>复核统计</summary>

[GitHub 的侧栏统计](https://github.com/github-linguist/linguist/blob/main/docs/how-linguist-works.md#how-linguist-works-on-githubcom)由后台任务计算，可能晚于默认分支更新。表中数字取自对应提交，未使用语言覆盖规则。

在仓库根目录运行 `github-linguist --breakdown`。若要核对发布时的数字，可在两个独立目录中检出对应版本。

```sh
gem install github-linguist -v 9.8.2
git clone https://github.com/mohui666/Groundrise.git groundrise-040
git -C groundrise-040 checkout --detach 01a372db0d947b6ccae60e8ec516d1524c753fb9
(cd groundrise-040 && github-linguist --breakdown)
git clone --branch v0.3.0 --depth 1 https://github.com/mohui666/Groundrise.git groundrise-030
(cd groundrise-030 && github-linguist --breakdown)
```

v0.4.0 包含 54 个 Rust 文件，Linguist 默认排除 `examples/` 里的两个示例。计入统计的 52 个 Rust 文件共 402,975 字节，8 个 Swift 文件共 72,155 字节。

</details>

## 开发

使用 Rust 2024、Rust 1.88 或更高版本和仓库内的 `Cargo.lock`。Mac 使用 Xcode 的 SwiftUI / AppKit 工具链构建前端。Windows 与 Linux 使用 Rust 和 egui。会话、凭据、采集、语音、操作与布局都在 Rust 里。

```sh
git clone https://github.com/mohui666/Groundrise.git
cd Groundrise
cargo test --locked
```

<details>
<summary><strong>macOS</strong></summary>

```sh
Scripts/build.sh
Scripts/install.sh
~/.local/bin/groundrise settings
~/.local/bin/groundrise practice
```

要同时打包两种架构，先安装 `aarch64-apple-darwin` 和 `x86_64-apple-darwin` 两个 Rust target，再用 `UNIVERSAL=1 Scripts/build.sh`。本地升级可用 `KEEP_PAIRED=0 Scripts/install.sh` 跳过旧连接组件。发布包只包含当前版本的 Rust 程序。

经常重新编译时，可用 `SIGN_IDENTITY` 指定同一个 Apple 开发者签名身份。安装器会保留证书签名包的原始内容，只有本地临时签名的构建会尝试带上旧连接组件。升级前先退出正在运行的安装版。

```sh
Scripts/test.sh
Scripts/validate-local.sh --ui
Scripts/validate-local.sh --desktop
Scripts/validate-local.sh --realtime
Scripts/validate-local.sh --voice /path/to/guide.wav
```

`--ui` 用原生视图实际点击并导出动画帧。`--desktop` 打开专用测试窗口，独立测试进程需要辅助功能和屏幕录制授权。最后两条会实际调用 API，使用已安装的应用。语音样本需为 24 kHz 单声道、16 位 PCM WAV，内容应要求给相册按钮画箭头并保持未收藏状态。

</details>

<details>
<summary><strong>Windows x64</strong></summary>

使用稳定版 Rust MSVC、Visual Studio C++ 生成工具和 Windows SDK。先在开发者终端中构建。

```powershell
cargo build --release --locked --bins
.\target\release\groundrise.exe settings
cargo test --locked --test windows -- win32_desktop --ignored --nocapture
```

最后一条命令创建一次性窗口并向它发送测试输入。运行界面需要支持 OpenGL 的显示驱动。OCR 使用 Windows 已安装的识别语言。

兼容层的结果随显示驱动变化。在 Mac 的 Whisky / Wine 11.19 中，相同测试无法读取完整的窗口画面。Mac 用户请直接使用原生安装包。

</details>

<details>
<summary><strong>Ubuntu 24.04 / X11</strong></summary>

```sh
sudo apt-get install build-essential pkg-config cmake libasound2-dev libgl1 libegl1 libxkbcommon-x11-0 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxtst6 libsecret-tools tesseract-ocr tesseract-ocr-chi-sim
cargo build --locked --release --bins
./target/release/groundrise settings
```

密钥环需要已解锁的 Secret Service。Tesseract 提供可选的文字定位。部分程序会忽略定向事件，中文输入取决于应用和输入法支持。用独立虚拟桌面验证键鼠时，安装 `xvfb` 和 `xauth` 后运行下面的命令。

```sh
xvfb-run -a -s '-screen 0 1280x800x24 +extension Composite' sh -c 'GROUNDRISE_TEST_DISPLAY="$DISPLAY" cargo test --locked --test desktop -- --ignored --nocapture'
```

</details>

<details>
<summary><strong>命令行与项目结构</strong></summary>

| 命令 | 用途 |
| --- | --- |
| `groundrise open` / `settings` / `practice` | 启动浮窗、设置或相册 |
| `groundrise status` / `test` | 检查配置、实测两个连接 |
| `groundrise setup` | 在终端隐藏输入密钥 |
| `groundrise connect` / `logout` | 手动连接或移除现有凭据 |

- [src/core](src/core)　流式会话、语音、画面、标注和动画
- [src/runtime](src/runtime)　任务调度、采集线程与设备生命周期
- [src/link](src/link)　系统密钥存储和 Realtime 连接
- [src/platform](src/platform)　macOS、Windows 和 Linux 适配
- [ui/macos](ui/macos) · [src/desktop](src/desktop)　两个前端
- [examples/identity.rs](examples/identity.rs)　日出图标生成器。在 Mac 运行 `Scripts/icons.sh` 可重新生成图标和动画分层
- [tests](tests)　流式协议、窗口输入、旧版布局和多种显示缩放下的回归测试

</details>

---

Groundrise 是独立社区项目，与 OpenAI 无隶属关系。Windows、Linux 的中文后备字体取自 [Noto Sans CJK SC](assets/fonts/NOTICE.md)，随附 [SIL OFL 1.1](assets/fonts/OFL.txt)。
