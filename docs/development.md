# MyTip 开发与发布

[返回项目首页](../README.md)

## 本地开发

下列命令都从仓库根目录运行。Windows 11 x64 上准备 Node.js 22.12+、Rust 稳定版（MSVC 工具链）、Visual Studio C++ 生成工具和 Edge WebView2 Runtime。安装依赖并启动开发窗口：

```powershell
npm ci
npm run tauri -- dev
```

## 测试与打包

```powershell
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri -- build
```

Windows 原生构建的 NSIS 安装包位于 `src-tauri/target/release/bundle/nsis/`。Windows GNU x64 交叉构建需要将运行库一起打包，先执行 `npm run tauri -- build --target x86_64-pc-windows-gnu --no-bundle`，再执行 `npm run tauri -- bundle --target x86_64-pc-windows-gnu --config src-tauri/windows-gnu-bundle.json`。

### Windows 回归测试

在 Windows 的 Node.js 22.13+ 环境运行下列命令，可用 1 万条历史提醒和 200 条当日待办验证分页、返回焦点与翻月耗时。脚本还验证每小时、每周和每月提醒的完成、跳过、结束，以及系统配色切换、农历节气、闰日跨月和托盘恢复。模拟时钟只作用于测试窗口。QA 构建使用独立应用标识，脚本在临时目录生成数据库、运行 WebView2 并清理测试副本。正式打包时运行上方的常规构建命令。

```powershell
npm run tauri -- build --no-bundle --config scripts/qa.tauri.json
node scripts/test-windows-calendar.mjs src-tauri/target/release/mytip.exe
```

同一命令加上 `--settings-only` 可单独验收设置窗口，包括桌面透明度取样、托盘开关、原生备份对话框和重启后的设置。

### 常驻资源与采样

Windows 的 SQLite 文件位于 `%APPDATA%\app.mytip.calendar\calendar.sqlite3`。Rust 调度线程等待最近的到期时间，改期、完成、唤醒或系统校时会触发重算。界面隐藏时暂停倒计时刷新；支持低内存模式的 WebView2 进入托盘后会收到降低内存使用的请求。

在 PowerShell 中执行以下命令可采样当前应用及其 WebView2 子进程。分别在卡片可见和托盘隐藏状态运行一次，每次默认 10 分钟，输出后半程私有工作集和专用字节中位数、全程采样峰值与 CPU 均值。

```powershell
.\scripts\measure-idle.ps1 -AppProcessId (Get-Process mytip).Id
```

两种配色共用组件，颜色集中定义在 `src/style.css`。性能目标、长时间运行测试和交互验收条件见[开发计划](development-plan.md)和[UI 规范](ui-spec.md)。

## 发布到 GitHub

将工作流随项目提交到 GitHub 后，在需要打包的提交上创建并推送 `v主版本.次版本.修订号` 标签。例如：

```sh
git tag -a v1.0.0 -m "MyTip 1.0.0 更新说明"
git push origin v1.0.0
```

新建 Release 时会使用附注标签中的文字作为发布说明。三个平台打包成功后，在仓库的 **Releases → 对应标签 → Assets** 可直接下载安装包。CI 从标签读取版本，例如 `v1.0.0` 对应 `1.0.0`。已有的 Release 会保留说明和附件，工作流会补齐缺少的安装包。[查看所有版本](https://github.com/underway2014/mytip/releases)

成功构建的原始压缩包也保存在 **Actions → Desktop packages → Artifacts**。需要补发旧版本时，可在 **Actions → Publish desktop installers → Run workflow** 输入原标签，复用该标签提交上仍可下载的构建产物。

| 下载项 | 构建环境 | 安装包 |
| --- | --- | --- |
| `windows-x64` | Windows Server 2022，MSVC | NSIS `.exe`，适用于 x64 Windows |
| `macos-universal` | macOS 15 | 通用 `.dmg`，支持 Apple Silicon 和 Intel |
| `ubuntu-x64` | Ubuntu 22.04 LTS | `.deb`，适用于 amd64 Ubuntu |

Windows 安装包未签名。macOS 应用使用临时签名（ad hoc），未经过 Apple 公证。

## 同步到阿里云 OSS

客户端固定读取 `https://mytip.oss-cn-beijing.aliyuncs.com/lastest.json`。先上传安装包到 `mytip` Bucket 根目录，确认可以匿名下载，再上传清单到 `lastest.json`，设置 `Content-Type: application/json` 和 `Cache-Control: no-cache`。Windows 单平台示例如下：

```json
{
  "version": "0.8.6",
  "minSupportedVersion": "0.8.6",
  "notes": "启动时检查更新，支持配置最低版本。",
  "files": ["MyTip_0.8.6_x64-setup.exe"]
}
```

`minSupportedVersion` 为可选字段，不能高于 `version`。缺少该字段的旧清单按可选更新处理。当前版本等于最低版本时仍可继续编辑。

`files` 只填写已上传的文件名。发布其他平台时，可追加 `MyTip_0.8.6_universal.dmg` 和 `MyTip_0.8.6_amd64.deb`。版本号使用三段数字，说明使用纯文本。也可从本地安装包生成清单：

```sh
python3 scripts/oss-release.py 0.8.6 release/MyTip_0.8.6_x64-setup.exe --min-supported-version 0.8.6 --notes "启动时检查更新，支持配置最低版本。" > release/lastest.json
```

需要自动同步时，在 GitHub Actions 中配置仓库变量 `MYTIP_PUBLISH_OSS=true`，并添加 Secrets `OSS_ACCESS_KEY_ID` 和 `OSS_ACCESS_KEY_SECRET`。发布账号需要安装包和清单的读取、写入权限，这些对象需要允许匿名读取。仓库变量 `MYTIP_MIN_SUPPORTED_VERSION` 用于设置发布门槛。自动发布未指定门槛时沿用线上清单已有的值。工作流从正式 Release 下载三个平台的安装包，逐一上传并校验公开下载内容，再更新清单。重跑旧版本的任务会保留较新的清单。
