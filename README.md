# 若叶睦桌宠

基于 [BongoCat v2.4.1](https://github.com/ayangweb/BongoCat/tree/47a73ed1765b13fdd674ec356d51b5b16a6b5a5b) 二次开发的 Windows 桌面宠物。小睦会在桌面上散步、趴桌发呆，听到音乐播放时还会拿起七弦吉他。

| 弹吉他 | 趴桌发呆 |
| --- | --- |
| ![小睦拨弦](previews/shoulder-final/strum.png) | ![小睦趴桌](previews/shoulder-final/desk.png) |

## 桌面互动

- 鼠标滚轮每格调整 5 个百分点，右键拖动也能缩放。右键单击打开[圆形菜单](Mutsumi-radial-menu.png)。
- 开启自主散步后，小睦随机停留 15～45 秒再走，方向和距离随机。也可以手动让她向右走一段。
- 通常 30 秒未操作桌宠后，随机弹琴或趴桌约 5 秒。两个动作都沿用校服造型。
- QQ 音乐等播放器播放音乐时会持续演奏。通过 Windows 媒体状态及播放器音频会话判断播放情况，无需录音。

## 从源码运行

源码位于 [BongoCat/](BongoCat/)。准备 Windows x64、MSVC C++ 构建工具、Windows SDK、Git 和 Rustup。项目使用 Rust 1.97.1。

1. 从 [Live2D 官方下载页](https://www.live2d.com/en/sdk/download/native/) 获取 Cubism SDK for Native 5-r.5，按许可使用。将 SDK 的 `Core` 目录放在 `BongoCat/vendor/cubism/5-r.5/Core/`。Windows 构建需要其中的 `lib/windows/x86_64/143/Live2DCubismCore_MD.lib`。详见 [SDK 版本与许可](BongoCat/docs/cubism/cubism-sdk-source-and-license.md)。
2. 在仓库根目录打开 PowerShell，运行以下命令。

```powershell
Set-Location .\BongoCat
$env:CARGO_PROFILE_DEV_DEBUG = '0'
cargo build --config 'profile.dev.package.tiny-skia.opt-level=3' --config 'profile.dev.package.tiny-skia-path.opt-level=3' --locked -p bongocat-app
if ($LASTEXITCODE -eq 0) { & .\target\debug\bongocat-app.exe }
```

3. 在设置中导入并选中自己有权使用的若叶睦 Live2D 模型，关闭窗口模式，按需打开自主散步。若水平跟随方向相反，可切换水平指针跟随镜像。

**模型依赖**　公开源码不含小睦的 Live2D 模型本体、可编辑工程或 Cubism Core。专属动作依赖适配的 2048 × 2048 模型画布、部件名称和网格，其他模型未必支持。运行专属模型的本地测试时，将模型目录放到仓库根目录下的 `model/Mutsumi/`。侧身步态使用 `assets/live2d/mutsumi/mutsumi-turnaround.png`，单独移动程序时可将该图放在程序旁边。

桌面启动器示例位于 [tools/desktop-launcher/](tools/desktop-launcher/MutsumiLauncher.cs)。使用前请按实际安装目录调整 `Target`。也可直接运行构建出的应用。

## 源码与许可

本项目为非官方二次开发。桌宠逻辑主要在 [动作与模型](BongoCat/crates/bongocat-runtime/src/rendering/walk/)、[窗口交互](BongoCat/crates/bongocat-overlay/src/windows/) 和 [系统集成](BongoCat/crates/bongocat-platform/src/) 中。上游代码保留 [Apache-2.0 许可证](BongoCat/LICENSE)。角色、模型、第三方素材和 SDK 权利归各自权利人所有。
