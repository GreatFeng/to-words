// Content scripts only report videos that are actually playing and not muted.
// A background tab can keep playing sound, so do not require tab.active.
chrome.runtime.onMessage.addListener((message, sender) => {
  if (message?.type !== "caption" || !sender.tab) return;
  const caption = message.caption;
  if (!caption || typeof caption.text !== "string" || typeof caption.has_track !== "boolean"
      || typeof caption.playing !== "boolean") return;
  fetch("http://127.0.0.1:47836/caption", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(caption),
  }).catch(() => {});
});

const defaultTitle = "to_words · 开始或停止当前标签页字幕";
async function indicator(tabId, text, title = defaultTitle) {
  await chrome.action.setBadgeText({ tabId, text });
  await chrome.action.setTitle({ tabId, title });
}

chrome.runtime.onMessage.addListener((message, sender) => {
  if (sender.url !== chrome.runtime.getURL("offscreen.html") || message?.type !== "tab-ended") return;
  void indicator(message.tabId, "").catch(() => {});
});

let switching = false;
chrome.action.onClicked.addListener(async tab => {
  if (switching || tab.id == null) return;
  switching = true;
  try {
    const contexts = await chrome.runtime.getContexts({ contextTypes: ["OFFSCREEN_DOCUMENT"] });
    if (!contexts.length) {
      await chrome.offscreen.createDocument({
        url: "offscreen.html",
        reasons: ["USER_MEDIA"],
        justification: "仅处理用户点击选择的标签页音频，并保留本地播放",
      });
    }
    const previous = await chrome.runtime.sendMessage({ target: "offscreen", type: "stop" });
    if (previous === tab.id) return;
    const streamId = await chrome.tabCapture.getMediaStreamId({ targetTabId: tab.id });
    const result = await chrome.runtime.sendMessage({
      target: "offscreen", type: "start", streamId, tabId: tab.id,
    });
    if (!result?.ok) throw new Error(result?.error || "未连接到 to_words");
    await indicator(tab.id, "ON", "to_words · 正在识别本标签页，点击停止");
  } catch (error) {
    await indicator(tab.id, "!", "请开启 to_words 系统声音字幕并选择浏览器标签页 · " + error.message).catch(() => {});
  } finally {
    switching = false;
  }
});
