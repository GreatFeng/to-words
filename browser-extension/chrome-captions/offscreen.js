let active = null;

async function post(session, action, body = "1") {
  const response = await fetch("http://127.0.0.1:47836/tab/" + action + "/" + session.id, {
    method: "POST", body, signal: AbortSignal.timeout(1800),
  });
  if (!response.ok) throw new Error("to_words 未接收此标签页");
}

async function stop(session) {
  if (!session || session !== active) return null;
  active = null;
  session.stream?.getTracks().forEach(track => track.stop());
  session.playback?.close().catch(() => {});
  session.capture?.close().catch(() => {});
  await chrome.runtime.sendMessage({ type: "tab-ended", tabId: session.tabId }).catch(() => {});
  await post(session, "stop").catch(() => {});
  return session.tabId;
}

async function start({ tabId, streamId }) {
  const session = { tabId, id: crypto.randomUUID() };
  active = session;
  try {
    // Verify the desktop listener is in single-tab mode before sending any sound.
    await post(session, "start");
    session.stream = await navigator.mediaDevices.getUserMedia({
      audio: { mandatory: { chromeMediaSource: "tab", chromeMediaSourceId: streamId } },
      video: false,
    });
    session.stream.getAudioTracks()[0].onended = () => void stop(session);
    // Chrome suppresses normal tab playback during capture. Keep it at native quality.
    const playback = session.playback = new AudioContext();
    playback.createMediaStreamSource(session.stream).connect(playback.destination);
    const capture = session.capture = new AudioContext({ sampleRate: 16000 });
    await capture.audioWorklet.addModule("pcm.js");
    const sink = new AudioWorkletNode(capture, "tab-pcm", {
      channelCount: 1, channelCountMode: "explicit", numberOfOutputs: 0,
    });
    let pending = 0;
    let queue = Promise.resolve();
    sink.port.onmessage = ({ data }) => {
      if (session !== active || pending >= 5) return;
      pending++;
      queue = queue.then(() => session === active && post(session, "audio", data))
        .catch(() => stop(session)).finally(() => pending--);
    };
    sink.onprocessorerror = () => void stop(session);
    session.input = capture.createMediaStreamSource(session.stream);
    session.input.connect(sink);
    session.sink = sink;
    await Promise.all([capture.resume(), playback.resume()]);
    return { ok: active === session };
  } catch (error) {
    await stop(session);
    return { ok: false, error: error.message };
  }
}

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (message?.target !== "offscreen" || sender.tab) return;
  if (message.type === "stop") stop(active).then(reply);
  else if (message.type === "start") start(message).then(reply);
  else return;
  return true;
});
