// The AudioContext resamples to 16 kHz and mixes to mono before this node.
class TabPcm extends AudioWorkletProcessor {
  packet = new Int16Array(1600);
  offset = 0;

  process(inputs) {
    const samples = inputs[0][0];
    if (!samples) return true;
    for (const sample of samples) {
      this.packet[this.offset++] = Math.round(Math.max(-1, Math.min(1, sample)) * 32767);
      if (this.offset === this.packet.length) {
        this.port.postMessage(this.packet.buffer, [this.packet.buffer]);
        this.packet = new Int16Array(1600);
        this.offset = 0;
      }
    }
    return true;
  }
}
registerProcessor("tab-pcm", TabPcm);
