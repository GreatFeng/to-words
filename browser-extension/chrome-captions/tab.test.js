const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const test = require("node:test");

function run(file, mocks) {
  vm.runInNewContext(fs.readFileSync(__dirname + "/" + file, "utf8"), mocks);
}

test("worklet keeps packet boundaries and clips signed 16-bit mono samples", () => {
  let Processor;
  const packets = [];
  run("pcm.js", {
    AudioWorkletProcessor: class { port = { postMessage: data => packets.push(new Int16Array(data)) }; },
    registerProcessor: (name, ctor) => { assert.equal(name, "tab-pcm"); Processor = ctor; },
  });
  const worklet = new Processor();
  for (let i = 0; i < 25; i++) {
    worklet.process([[new Float32Array(128).fill(i % 2 ? -2 : 2)]]);
  }
  assert.equal(packets.length, 2);
  assert.equal(packets[0].byteLength, 3200);
  assert.equal(packets[0][128], -32767);
  assert.equal(packets[1][0], 32767);
  assert.equal(packets[1][64], -32767);
});

test("tab capture requires desktop opt-in, preserves playback and releases streams on disconnect", async () => {
  let listener, enabled = false, captures = 0, stopped = 0, sink;
  const requests = [], connections = [];
  const track = { stop: () => stopped++ };
  run("offscreen.js", {
    crypto, AbortSignal,
    chrome: { runtime: {
      onMessage: { addListener: callback => { listener = callback; } },
      sendMessage: async () => {},
    } },
    fetch: async (url, args) => {
      requests.push([new URL(url).pathname.split("/")[2], args.body]);
      return { ok: enabled };
    },
    navigator: { mediaDevices: { getUserMedia: async constraints => {
      assert.equal(constraints.video, false);
      assert.equal(constraints.audio.mandatory.chromeMediaSourceId, "chosen");
      captures++;
      return { getAudioTracks: () => [track], getTracks: () => [track] };
    } } },
    AudioContext: class {
      constructor(options) { this.rate = options?.sampleRate; }
      audioWorklet = { addModule: async () => {} };
      destination = "speaker";
      createMediaStreamSource() { return { connect: target => connections.push([this.rate, target]) }; }
      async resume() {}
      async close() {}
    },
    AudioWorkletNode: class { constructor() { sink = this; this.port = {}; } },
  });
  const message = type => new Promise(resolve => listener({ target: "offscreen", type, tabId: 7, streamId: "chosen" }, {}, resolve));
  assert.equal((await message("start")).ok, false);
  assert.equal(captures, 0);
  enabled = true;
  assert.equal((await message("start")).ok, true);
  assert.deepEqual(connections, [[undefined, "speaker"], [16000, sink]]);
  enabled = false;
  sink.port.onmessage({ data: new ArrayBuffer(3200) });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(stopped, 1);
  assert.equal(requests.at(-2)[0], "audio");
  assert.equal(requests.at(-1)[0], "stop");
  assert.equal(await message("stop"), null);
  enabled = true;
  await message("start");
  assert.equal(await message("stop"), 7);
  assert.equal(stopped, 2);
});
