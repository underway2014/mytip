# 桌角日历 MyTip

MyTip 是一款支持 AI 助手的桌面日历和备忘录。桌角卡片显示公历、农历和最近的待办。你可以点「＋」手动记一件事，也可以让加载了 MyTip Skill 的 AI 助手把对话里约好的回电时间设为提醒，之后直接在对话中改期或取消。

**提醒数据完全保存在本机**，断网也能在 MyTip 中创建提醒并按时收到通知。

![MyTip 的外观设置窗口和显示三条待办的半透明桌角卡片](docs/images/mytip-settings-and-card.png)

## 创建第一条提醒

1. 把卡片拖到桌角，鼠标移入卡片后点「＋」。
2. 输入「给陈老师回电话」，选好日期和时间并保存。如果是「下班打卡」，可以把重复周期设为「每天」。
3. 到点后，在屏幕中央的提醒上点「完成」或「延后 10 分钟」。延后本次，下一次仍按原计划提醒。

点日期可以翻月历。点桌角卡片上的「×」可收进托盘，提醒继续运行。调整透明度、启用 3D 提醒或换电脑时恢复备份的步骤见[使用指南](docs/user-guide.md)。

## 用 AI 管理提醒

打开「设置 → AI 管理提醒 → 导出 AI Skill」，将 ZIP 中的 `mytip-reminders` 文件夹解压到同一台电脑上支持运行本机命令的 AI 助手技能目录，按助手的方式加载。随后就可以在对话里说：

- “明天下午三点提醒我给陈老师回电话。”
- “把刚才那通电话的提醒改到四点。”
- “取消今天这次下班打卡提醒。”

助手可以查找、添加、编辑和删除待办。重复提醒默认只处理选中的一次。查找时助手会收到匹配提醒的标题和时间，对话内容由所选助手处理。[查看 Skill 与命令示例](skills/mytip-reminders/SKILL.md)

## 下载

| 系统 | 阿里云 OSS 直链（v0.9.0） |
| --- | --- |
| Windows x64 | [下载安装程序（.exe）](https://mytip.oss-cn-beijing.aliyuncs.com/MyTip_0.9.0_x64-setup.exe) |
| macOS，支持 Apple 芯片和 Intel | [下载通用版（.dmg）](https://mytip.oss-cn-beijing.aliyuncs.com/MyTip_0.9.0_universal.dmg) |
| Ubuntu amd64 | [下载软件包（.deb）](https://mytip.oss-cn-beijing.aliyuncs.com/MyTip_0.9.0_amd64.deb) |

GitHub 提供最新版本的安装包和更新说明。[前往 GitHub Releases](https://github.com/underway2014/mytip/releases/latest)

## 开发与扩展

- [开发与发布](docs/development.md) · 本地运行、测试、打包，以及发布到 GitHub 和 OSS。
- [3D 提醒插件创作指南](docs/scene-plugins.md) · 从示例制作、预览和导入自己的提醒角色。
