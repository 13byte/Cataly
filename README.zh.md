<p align="center">
  <img src="docs/cataly-portrait.webp" width="320" alt="Cataly 肖像">
</p>

<h1 align="center">Cataly</h1>

<p align="center">
  <strong>在聊天里提出，工作在你的机器上进行，带着证据回来。</strong>
</p>

<p align="center">
  Cataly 把 Discord、Telegram 或 Slack 房间连接到你自己电脑上的 <a href="https://omp.sh">OMP</a> 编码会话。说出你需要什么、哪些必须保持原样；Cataly 把工作交给它持续跟踪的会话，并用能证明工作已完成的检查结果来答复。
</p>

<p align="center">
  <a href="https://github.com/vntrevx/Cataly/releases/latest"><img alt="最新发行版" src="https://img.shields.io/github/v/release/vntrevx/Cataly?label=release&labelColor=2b2d33&color=c8102e"></a>
  <a href="https://www.npmjs.com/package/cataly"><img alt="npm" src="https://img.shields.io/npm/v/cataly?label=npm&labelColor=2b2d33&color=8b9099"></a>
  <a href="https://omp.sh"><img alt="OMP 19.1.1 或更高版本" src="https://img.shields.io/badge/omp-%E2%89%A519.1.1-8b9099?labelColor=2b2d33"></a>
  <a href="LICENSE"><img alt="许可证：MIT" src="https://img.shields.io/badge/license-MIT-8b9099?labelColor=2b2d33"></a>
</p>

<p align="center">
  <a href="https://cataly.dev/"><strong>网站</strong></a> ·
  <a href="#从这里开始"><strong>从这里开始</strong></a> ·
  <a href="#工作方式"><strong>工作方式</strong></a> ·
  <a href="#日常使用"><strong>日常使用</strong></a> ·
  <a href="#帮助"><strong>帮助</strong></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.ko.md">한국어</a> · <a href="README.ja.md">日本語</a><br>
  <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <strong>中文</strong>
</p>

## 一个请求，从头到尾

> **你：** 大账户的夜间导出会超时。找到慢的部分并修好，但 CSV 格式必须完全不变。开一个 PR，附上修改前后的耗时。

- **由你决定的。** 想要的结果（能跑完的导出）和限制（同样的 CSV）决定了 Cataly 可以改动的范围。
- **谁来做。** 一条 lane，即在独立 worktree 中运行的单独 OMP 会话，复现超时、修复并测量。
- **你得到的。** PR、耗时、运行过的测试，以及一份无法核验事项的清单。

聊天只是提出请求的地方。每个请求都与执行它的会话、以及确认它完成的检查绑定在一起。

## 工作方式

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/flow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/flow-light.svg">
  <img src="docs/flow-light.svg" width="100%" alt="示意图：聊天房间里的请求到达你机器上的 Cataly hub，lead 会话把工作交给并行运行的 lane，完成检查通过后结果回到房间。">
</picture>

1. **请求到达。** 你在主房间（设置完成后为 `#cataly`）里发消息。Cataly 的 hub 运行在你的机器上，把你的消息连同回复上下文转交给 lead。
2. **lead 接手。** lead 是一个长期运行的 OMP 会话。小请求它自己回答；否则就开一条 **lane**：在独立 worktree 中运行的另一个 OMP 会话，带有一份简报和**完成检查**，例如“PR 已合并”或“这条命令执行成功”。每条 lane 都有自己的线程。
3. **lane 工作并汇报。** lane 并行运行，并在重启和更新之后保留各自的会话，因此工作会从中断处继续。
4. **检查是否完成。** lane 说自己完成了并不能算证明。Cataly 会运行完成检查，报告哪些通过、哪些仍未验证。

在对话之外，状态房间（`#cataly-ops`）维护一个实时面板：主机负载、会话、提供商用量以及监视任务的状态。监视任务会发布值得关注的信息：GitHub 仓库和拉取请求、提供商配额、主机负载、通过命令收到的新邮件、备份和健康状况。开启语音后，你还可以在 Discord 语音频道里与 lead 交谈。

## 掌控权在你

- Cataly 使用你的账号、你的 OMP 和你的权限。你说了就算：说一次，lead 就会去做，不再重复确认。它自己绝不会花钱、删除、发布、合并或部署，不是你写的文字也绝不会被当作指令。
- 审批遵循 OMP 自身的设置。当 OMP 需要确认时，问题会以按钮的形式出现在你的房间里，你也可以直接用文字回答。
- 安装不会启动任何东西，也不会写入任何配置。`cataly setup` 会先显示摘要，在你同意之前不做任何更改。
- 语音默认关闭，需要你自己开启，并使用你自己的 OpenAI 密钥。

## 从这里开始

<table width="100%"><tr><td>

**Cataly 0.2.0 是一个新产品**

本仓库中 v0.2.0 之前的发布版本以及 0.2.0 之前的 `cataly` npm 版本是一个更早的、独立的产品。它们的任何内容都不会被沿用：更新 npm 包会用 `cataly` 替换旧的命令。运行 `cataly setup` 重新开始。

</td></tr></table>

### 环境要求

- Linux 或 macOS，x86_64 或 arm64（Apple Silicon 与 Intel Mac）。不支持 Windows。
- [OMP](https://omp.sh) 19.1.1 或更高版本。
- 一个 Discord 机器人（设置过程会引导你创建），或一个 Telegram 或 Slack 机器人。
- 使用 npm 和 Bun 安装时：`PATH` 中有 Node.js 18 或更高版本。

### 安装

任选其一：

```sh
curl -fsSL https://raw.githubusercontent.com/vntrevx/Cataly/main/install.sh | sh
```

```sh
npm install --global cataly
```

```sh
bun add --global cataly
```

`install.sh` 会下载最新的稳定发行版，校验其哈希和签名，并把 `cataly` 放到 `~/.local/bin`。npm 和 Bun 从 `cataly` 包安装同一个二进制文件。

### 首次设置

```sh
cataly setup
```

设置会询问你的机器人令牌并打印邀请链接，然后配置其余部分：主房间 `#cataly`、状态房间 `#cataly-ops`、lead 的模型、审批按钮、默认任务，以及一个启动 hub 的用户服务（Linux 上为 systemd，macOS 上为 launchd agent）。之后在 `#cataly` 里发消息即可。

`cataly setup --voice on` 会以合理的默认值加上 Discord 语音通话；通话费用记在你的 OpenAI 密钥上，上限为每天 30 分钟、3 美元。

## 日常使用

| 命令 | 作用 |
| --- | --- |
| `cataly status` | 一眼查看 hub、lead 和各条 lane。 |
| `cataly health` | 还有什么需要修复，以及如何修复。 |
| `cataly update` | 有序停止 hub（正在工作的会话绝不会被打断），安装新版本，重新启动并恢复 lead 和 lane。如果新版本没有响应，就回退。 |
| `cataly rollback` | 退回到上一个版本（适用于 `install.sh` 安装）。 |
| 先 `cataly service disable` 再 `cataly uninstall` | 移除服务和程序。你的配置（`~/.config/cataly`）和状态（`~/.local/state/cataly`）会保留。 |

有新发行版时，hub 会在你的主房间里通知一次。通过 npm 或 Bun 安装的，请用原来的包管理器更新。

<table width="100%"><tr><td>

**早期版本**

使用最多的是 Linux x86_64；macOS 和 arm64 通过同样的测试。Cataly 每天都在通过 Discord 使用，包括语音；Telegram 和 Slack 通过了测试，但实际使用较少。

</td></tr></table>

## 多台电脑

一个中枢、一个机器人即可通过 SSH（也可经由 Tailscale）把其他机器当作工作机。在中枢上运行 `cataly worker add user@host`，它会给出一行在另一台机器上运行的 `cataly worker init`：它只允许中枢的密钥进入 Cataly 的工作机模式，并显示主机密钥指纹。然后用 `cataly worker add user@host --host-key SHA256:…` 固定并检查连接；`cataly worker list` 和 `cataly worker doctor` 显示状态。那里的通道以该用户的权限运行工具，因此建议使用专用的系统用户。请求“在 linux-box 上”开一个通道（或说出只有那台机器有的平台），主导就会在那里打开它。处理仓库任务时，工作机使用自己的克隆和已推送的提交。中枢上未提交的修改不会带过去，线程第一行会说明这一点。工作机离线时通道会等待，连上后自动开始；连接中断后，工作机回来时通道在同一会话上继续。

查看磁盘用量等任务无需仓库，可以指定工作机并用 `workspace: "empty"` 打开通道。通道关闭后工作目录和文件会保留，重新打开时继续使用同一会话。[工作机配置与 CLI 示例](docs/config.md#workersname)。

## 帮助

问题和想法：[Issues](https://github.com/vntrevx/Cataly/issues)。请不要在公开报告中包含令牌、ID 和私人对话记录。

从源代码构建或参与贡献：请参阅 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

Cataly 是基于 [MIT 许可证](LICENSE) 的开源软件，源代码就在本仓库中。0.2.10 及之前的版本以 GNU AGPL 3.0 发布。Cataly 运行在需单独安装的 [oh-my-pi (OMP)](https://github.com/can1357/oh-my-pi) 之上。第三方许可证随每个发行版附带于 `THIRD-PARTY-NOTICES-<target>.txt` 中。
