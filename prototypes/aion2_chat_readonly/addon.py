"""Opt-in mitmproxy addon: observe inbound public chat, never alter flows."""

from __future__ import annotations

import os
import queue
import json
import subprocess
import sys
import threading
from pathlib import Path
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))

from chat_core import ChatLine, RecentMessages, public_chat_lines

CHAT_HOST = "limep2-pub.global.plaync.com"
CHAT_PATH = "/stomp"
PENDING_LIMIT = 128


class ReadOnlyChatProbe:
    def __init__(self):
        self.recent = RecentMessages()
        self.pending: queue.Queue[ChatLine | None] = queue.Queue(maxsize=PENDING_LIMIT)
        self.worker: threading.Thread | None = None
        self.target_connections = 0
        self.inbound_frames = 0

    def running(self):
        if hasattr(sys.stdout, "reconfigure"):
            sys.stdout.reconfigure(encoding="utf-8", errors="backslashreplace")
        self.worker = threading.Thread(target=self._translate_loop, name="chat-probe", daemon=True)
        self.worker.start()
        print("[to_words] 聊天只读验证已启动；仅观察指定 PlayNC 聊天连接。", flush=True)

    def websocket_start(self, flow):
        request = getattr(flow, "request", None)
        if request and request.host.lower().rstrip(".") == CHAT_HOST:
            if urlsplit(request.path).path == CHAT_PATH:
                self.target_connections += 1
                print("[to_words] 已连接目标聊天 WebSocket。", flush=True)

    def websocket_message(self, flow):
        request = getattr(flow, "request", None)
        websocket = getattr(flow, "websocket", None)
        if request is None or websocket is None or not websocket.messages:
            return
        if request.host.lower().rstrip(".") != CHAT_HOST:
            return
        if urlsplit(request.path).path != CHAT_PATH:
            return
        message = websocket.messages[-1]
        if message.from_client or getattr(message, "injected", False):
            return
        self.inbound_frames += 1
        lines = public_chat_lines(message.content)
        if not lines and self.inbound_frames in (1, 10, 50):
            print(
                f"[to_words] 已收到 {self.inbound_frames} 个目标入站帧，尚无可显示公开聊天。",
                flush=True,
            )
        for line in lines:
            if not self.recent.accept(line):
                continue
            try:
                self.pending.put_nowait(line)
            except queue.Full:
                print("[to_words] 聊天处理队列已满，跳过一条消息。", flush=True)

    def _translate_loop(self):
        python = os.environ.get("TW_CHAT_WORKER_PYTHON", "python")
        try:
            process = subprocess.Popen(
                [python, "-u", str(Path(__file__).with_name("worker.py"))],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except OSError as error:
            print(f"[to_words] 翻译工作进程启动失败：{error}", flush=True)
            return
        reader = threading.Thread(
            target=self._relay_worker_output,
            args=(process,),
            name="chat-probe-output",
            daemon=True,
        )
        reader.start()
        try:
            while True:
                line = self.pending.get()
                if line is None:
                    break
                try:
                    process.stdin.write(
                        json.dumps({"nickname": line.nickname, "text": line.text}, ensure_ascii=False)
                        + "\n"
                    )
                    process.stdin.flush()
                except (BrokenPipeError, OSError):
                    print("[to_words] 翻译工作进程已退出，聊天验证已停止。", flush=True)
                    break
        finally:
            if process.stdin is not None:
                process.stdin.close()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.terminate()
            reader.join(timeout=2)

    @staticmethod
    def _relay_worker_output(process):
        for line in process.stdout:
            print(line.rstrip("\r\n"), flush=True)

    def done(self):
        try:
            self.pending.put_nowait(None)
        except queue.Full:
            pass
        if self.worker is not None:
            self.worker.join(timeout=2)


addons = [ReadOnlyChatProbe()]
