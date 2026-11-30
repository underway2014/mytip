# 桌角日历 MyTip

Windows 桌角的 240 × 140 日历卡片。点日期打开月历，点加号添加本地提醒。新建提醒默认在屏幕中央显示动效卡片，可直接完成或延后 10 分钟，也可在表单中改选 Windows 系统通知。鼠标移入卡片或按 Tab 聚焦时，右上角显示「＋」和「×」。点「×」收起到托盘，提醒继续运行。点托盘图标可唤回卡片，右键托盘可显示日历、添加提醒、切换置顶或退出。完全退出期间错过的事项会在下次启动时出现在卡片上。

[下载安装包（Windows、macOS、Ubuntu）](https://github.com/underway2014/mytip/releases/latest) · [0.4.3 版本说明](docs/release-0.4.3.md)

## 换电脑与恢复备份

1. 在电脑 A 右键托盘里的桌角日历，点「导出全部数据…」，选择保存位置。JSON 文件以明文保存提醒正文。
2. 把文件拷到电脑 B，在桌角日历的托盘菜单点「导入备份…」，选择这个文件。
3. 核对备份时间、待办数、已完成数与重复组数。确定后，电脑 B 的提醒和窗口设置会被替换，应用返回卡片。

单次及重复提醒、已完成记录、延后时间和系统通知处理记录都会迁移。置顶与窗口位置随备份恢复，脱离当前屏幕的位置会重新安置。登录启动沿用电脑 B 的选择。

每次确认恢复时，应用先在 `%APPDATA%\app.mytip.calendar\backups` 保存恢复前的 JSON。需要撤销时，从同一「导入备份…」入口选取该文件；成功提示会显示完整路径。

## 屏幕中央动效

新建提醒默认选「屏幕中央动效 → 手动收起」。到期时，卡片在鼠标所在屏幕中央停留，直到点击完成、延后或 ×。点击 × 会保留日历中的待办。也可选「6 秒后自动收起」，鼠标悬停或按钮获得焦点时暂停计时。

当前卡片停留时，后来到达的提醒会显示为「另有 N 条」。处理当前卡片后，按到达顺序显示下一批。同时到期的中央提醒合并显示；其中有一条选了手动收起，这一批就会等待操作。

重复提醒沿用创建时的停留方式，编辑本次只影响本次。0.4.0 和 0.4.1 已有的中央提醒及对应旧备份保留 6 秒自动收起。只有中央提醒显示「停留方式」。迁移含手动收起提醒的备份时，目标电脑请使用 0.4.2 或更新版本。

## 批量处理逾期提醒

点卡片上的逾期条数打开列表。同一重复计划的多次逾期合并成一行，点开可查看每次的日期和时间。点「批量处理」后可勾选整组、单次，或用「全选当前 N 条逾期」跨页选择。按钮上的数字是实际选中的次数。

点「完成 N 条」会把所选事项记入已完成记录。只选重复提醒时，也可以点「跳过 N 次」，后续重复计划会继续。进入批量模式后新到期的事项会留到下次处理。

## 提醒与日历

- 新建提醒时可选「不重复」「每小时」「每天」「每周」或「每月」。每小时从首次提醒的时间起算，例如 09:15、10:15、11:15。延后本次仍沿用原来的重复时间。每周沿用首次提醒的星期和本地时间。每月沿用首次选定的几号和本地时间，短月在月末提醒，例如 1 月 31 日、2 月最后一天、3 月 31 日。详情可完成本次，在「更多操作」中可编辑本次、跳过本次或结束整组。结束时保留已完成记录。
- 卡片和列表在时间旁标明重复周期，单次提醒省略标签。Windows 通知以「喝水 · 每小时」的形式显示单条重复提醒。点开详情可看完整规则，例如「每周五 15:00」。
- 重复事项到期时会自动安排下一次。电脑关闭多天后重开，卡片保留原先错过的事项，调度器直接安排下一次未来提醒。月历展示已安排的事项。
- 托盘右键可勾选「登录 Windows 时启动」，默认关闭。开启后登录时在托盘运行，手动打开应用可唤回卡片。
- 卡片、月历和表单随系统切换暖白或深色。月历选中日期下方显示农历，交节当天同时显示节气。日期资料覆盖 1901–2100 年，按香港天文台公历日期离线查询。[香港天文台对照表](https://www.hko.gov.hk/sc/gts/time/conversion.htm)

## 本地开发

Windows 11 x64 上准备 Node.js 22.12+、Rust 稳定版（MSVC 工具链）、Visual Studio C++ 生成工具和 Edge WebView2 Runtime。在项目根目录运行：

```powershell
npm ci
npm run tauri -- dev
```

## 验证与打包

```powershell
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri -- build
```

Windows 原生构建的 NSIS 安装包位于 `src-tauri/target/release/bundle/nsis/`。Windows GNU x64 交叉构建需要将运行库一起打包，先执行 `npm run tauri -- build --target x86_64-pc-windows-gnu --no-bundle`，再执行 `npm run tauri -- bundle --target x86_64-pc-windows-gnu --config src-tauri/windows-gnu-bundle.json`。

### 推送标签并打包

将工作流随项目提交到 GitHub 后，在需要打包的提交上创建并推送 `v主版本.次版本.修订号` 标签。例如：

```sh
git tag v1.0.0
git push origin v1.0.0
```

三个平台打包成功后，在仓库的 **Releases → 对应标签 → Assets** 可直接下载安装包。CI 从标签读取版本，例如 `v1.0.0` 对应 `1.0.0`。已有的 Release 会保留说明和附件，工作流会补齐缺少的安装包。[查看所有版本](https://github.com/underway2014/mytip/releases)

成功构建的原始压缩包也保存在 **Actions → Desktop packages → Artifacts**。需要补发旧版本时，可在 **Actions → Publish desktop installers → Run workflow** 输入原标签，复用该标签提交上仍可下载的构建产物。

| 下载项 | 构建环境 | 安装包 |
| --- | --- | --- |
| `windows-x64` | Windows Server 2022，MSVC | NSIS `.exe`，适用于 x64 Windows |
| `macos-universal` | macOS 15 | 通用 `.dmg`，支持 Apple Silicon 和 Intel |
| `ubuntu-x64` | Ubuntu 22.04 LTS | `.deb`，适用于 amd64 Ubuntu |

Windows 安装包未签名。macOS 应用使用临时签名（ad hoc），未经过 Apple 公证。

### 繁忙日、跨日与恢复回归

在 Windows 的 Node.js 22.13+ 环境运行下列命令，可用 1 万条历史提醒和 200 条当日待办验证分页、返回焦点与翻月耗时。脚本还验证每小时、每周和每月提醒的完成、跳过、结束，以及系统配色切换、农历节气、闰日跨月和托盘恢复。模拟时钟只作用于测试窗口。QA 构建使用独立应用标识，脚本在临时目录生成数据库、运行 WebView2 并清理测试副本。正式打包时运行上方的常规构建命令。

```powershell
npm run tauri -- build --no-bundle --config scripts/qa.tauri.json
node scripts/test-windows-calendar.mjs src-tauri/target/release/mytip.exe
```

## 数据与常驻资源

SQLite 文件位于 `%APPDATA%\app.mytip.calendar\calendar.sqlite3`。Rust 调度线程等待最近的到期时间，改期、完成、唤醒或系统校时会触发重算。界面隐藏时暂停倒计时刷新；支持低内存模式的 WebView2 进入托盘后会收到降低内存使用的请求。

在 PowerShell 中执行以下命令可采样当前应用及其 WebView2 子进程。分别在卡片可见和托盘隐藏状态运行一次，每次默认 10 分钟，输出后半程私有工作集和专用字节中位数、全程采样峰值与 CPU 均值。

```powershell
.\scripts\measure-idle.ps1 -AppProcessId (Get-Process mytip).Id
```

两种配色共用组件，颜色集中定义在 `src/style.css`。性能目标、长时间运行测试和交互验收条件见[开发计划](docs/development-plan.md)和[UI 规范](docs/ui-spec.md)。
