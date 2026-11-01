"""Synthetic protocol tests; no Aion2 connection is opened."""

import json
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from addon import ReadOnlyChatProbe
from chat_core import RecentMessages, public_chat_lines
from translation import Translator


def frame(chat, command="MESSAGE", message_id="1"):
    return (
        f"{command}\nmessage-id:{message_id}\n\n"
        + json.dumps({"jsonData": chat}, ensure_ascii=False)
        + "\0"
    ).encode("utf-8")


class ChatProbeTests(unittest.TestCase):
    def test_only_inbound_public_message_fields(self):
        chat = {
            "userName": "닉네임",
            "content": "안녕하세요",
            "authorization": "must-never-appear",
            "gameRoomKeyInfo": {"type": "WORLD", "roomKey": "private-id"},
        }
        lines = public_chat_lines(frame(chat))
        self.assertEqual(len(lines), 1)
        self.assertEqual((lines[0].nickname, lines[0].text), ("닉네임", "안녕하세요"))
        self.assertNotIn("must-never-appear", repr(lines))
        self.assertNotIn("private-id", repr(lines))
        self.assertEqual(public_chat_lines(frame(chat, command="SEND")), [])

    def test_private_and_invalid_messages_are_skipped(self):
        chat = {"userName": "A", "content": "비밀", "gameRoomKeyInfo": {"type": "ONE_ON_ONE"}}
        self.assertEqual(public_chat_lines(frame(chat)), [])
        chat["gameRoomKeyInfo"]["type"] = "WORLD"
        chat["receiverUserName"] = "B"
        self.assertEqual(public_chat_lines(frame(chat)), [])
        self.assertEqual(public_chat_lines(b"MESSAGE\n\n{bad json}\0"), [])

    def test_multiple_frames_and_short_deduplication(self):
        chat = {"alias": "A", "content": "hello", "gameRoomKeyInfo": {"type": "WORLD"}}
        lines = public_chat_lines(frame(chat, message_id="a") + frame(chat, message_id="b"))
        self.assertEqual(len(lines), 2)
        recent = RecentMessages(ttl_seconds=4)
        self.assertTrue(recent.accept(lines[0], now=100))
        self.assertFalse(recent.accept(lines[0], now=101))
        self.assertTrue(recent.accept(lines[0], now=105))

    def test_exact_local_word_lookup_is_read_only(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "words.db"
            connection = sqlite3.connect(path)
            connection.execute(
                "CREATE TABLE word_entries (id INTEGER PRIMARY KEY, library_name TEXT, "
                "key_text TEXT, value_text TEXT, quality_status TEXT, use_count INTEGER)"
            )
            connection.execute(
                "INSERT INTO word_entries VALUES (1,'user_words_cn_ko.json',"
                "'안녕하세요','你好','active',3)"
            )
            connection.commit()
            connection.close()
            translator = Translator(database=path)
            try:
                self.assertEqual(translator.translate("안녕하세요"), ("你好", "local"))
                self.assertEqual(translator.translate("안녕하세요"), ("你好", "memory"))
                self.assertEqual(translator.translate("없는 문장"), (None, ""))
            finally:
                translator.close()

    def test_addon_only_queues_target_server_messages(self):
        chat = {"alias": "A", "content": "안녕", "gameRoomKeyInfo": {"type": "WORLD"}}
        addon = ReadOnlyChatProbe()

        def flow(host="limep2-pub.global.plaync.com", path="/stomp", from_client=False):
            message = SimpleNamespace(content=frame(chat), from_client=from_client, injected=False)
            return SimpleNamespace(
                request=SimpleNamespace(host=host, path=path),
                websocket=SimpleNamespace(messages=[message]),
            )

        addon.websocket_message(flow(host="unrelated.plaync.com"))
        addon.websocket_message(flow(path="/other"))
        addon.websocket_message(flow(from_client=True))
        self.assertTrue(addon.pending.empty())
        addon.websocket_message(flow())
        self.assertEqual(addon.pending.get_nowait().text, "안녕")
        addon.websocket_message(flow())
        self.assertTrue(addon.pending.empty())

    def test_failed_ai_translation_is_temporarily_suppressed(self):
        translator = Translator(ai_key="test-key")
        calls = []

        def failing_request(text):
            calls.append(text)
            return None

        translator._ask_ai = failing_request
        self.assertEqual(translator.translate("안녕"), (None, "ai"))
        self.assertEqual(translator.translate("안녕"), (None, ""))
        self.assertEqual(calls, ["안녕"])
        self.assertEqual(translator.translate("!!!"), (None, ""))

    def test_worker_receives_only_minimal_pipe_record(self):
        result = subprocess.run(
            [sys.executable, str(Path(__file__).with_name("worker.py"))],
            input=json.dumps({"nickname": "닉네임", "text": "안녕"}, ensure_ascii=False) + "\n",
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=5,
            check=True,
        )
        self.assertIn("닉네임: 안녕", result.stdout)


if __name__ == "__main__":
    unittest.main()
