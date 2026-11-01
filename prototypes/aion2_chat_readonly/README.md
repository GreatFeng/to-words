# Aion2 聊天只读验证原型

这是一套与 `to_words.exe` 分开的本机原型。它只处理指定 PlayNC WebSocket 连接中**服务器发来的公开聊天 `MESSAGE`**，提取昵称和正文；不会发送聊天、修改网络消息、读取私聊、保存原始流量或将昵称发给翻译 API。仅在你主动运行时生效。

## 先做离线验证

在本目录运行：

```powershell
python -m unittest -v test_probe.py
python demo.py
```

离线验证无需安装证书、代理或运行游戏。`demo.py` 会尝试以只读方式查找项目根目录的 `to_words.db`；没有对应词条时显示“无本地译文”。

## 本机验证结果（2026-10-30）

本机的 `mitmdump.exe` 位于 `E:\mitmproxy`，版本为 12.3.1。插件已通过隔离加载检查，离线解析测试也通过。

`addon.py` 是供 mitmdump 加载的插件，本身不会启动代理或修改 Windows 设置。
mitmdump 的内置 Python 不含 SQLite，因此插件会启动本机的 `python` 来运行 `worker.py`，通过本地管道查询 SQLite 和翻译。若系统找不到正确的 Python，可用 `TW_CHAT_WORKER_PYTHON` 指定完整路径。

实机检测发现，Aion2 当前先连接本机 Clash Verge 的 `127.0.0.1:7897`，以及加速器的 `127.0.0.1:7413`。mitmproxy 的 `local:Aion2.exe` 模式启动时出现 `redirect daemon exited prematurely`；其 [Windows 重定向实现](https://github.com/mitmproxy/mitmproxy_rs/blob/main/mitmproxy-windows/redirector/src/main2.rs)还会跳过回环流量，不能靠这一模式观察上述连接。

另用 mitmproxy 上游模式接入 Clash，公开网页返回 HTTP 200，证明代理链本身可用。临时把当前用户系统代理改为 mitmproxy 端口后，即使重新启动 Aion2，游戏仍直接连 `7897/7413`，没有连 mitmproxy；因此未读到任何目标聊天 WebSocket 或聊天内容。此机器上不能仅凭系统代理切换完成验证。

测试后已将系统代理恢复到 `127.0.0.1:7897`，撤销当前用户的专用测试 CA，并删除全部专用证书目录。没有留下运行中的原型代理进程。除非能找到**只对 Aion2 聊天连接生效**的转发方式，否则不要再直接运行本机捕获命令。抓取加密 WebSocket 仍要求信任本机 CA，原理见 [mitmproxy 官方文档](https://docs.mitmproxy.org/stable/concepts/certificates/)；游戏对该连接方式的许可也未得到确认。

默认翻译顺序：项目根目录的 SQLite 词库精确匹配 → 内存缓存；没有词条则只显示原文。若以后明确启用 AI，需要设置环境变量 `TW_CHAT_ENABLE_AI=1` 和 `TW_CHAT_DEEPSEEK_API_KEY`，届时只向 DeepSeek 发送聊天正文。源语言默认为韩语 `ko`，目标语言默认为简体中文 `cn`，可分别用 `TW_CHAT_SOURCE_LANGUAGE`、`TW_CHAT_TARGET_LANGUAGE` 修改。`TW_CHAT_DB` 可指定其他 SQLite 词库路径。所有缓存仅保存在进程内存中，退出即清除。
