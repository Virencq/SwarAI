// Streaming area-average downsampler; preserves fractional sample phase
// across render quanta. Fixed output: mono 16 kHz PCM16LE, 20 ms frames.
class SwarCapture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.frame = new ArrayBuffer(640);
    this.view = new DataView(this.frame);
    this.offset = 0;
    this.credits = 0;
    this.failed = false;
    this.rate = sampleRate;
    this.remaining = this.rate;
    this.sum = 0;
    this.port.onmessage = ({data}) => {
      if (data === "credit") this.credits = Math.min(4, this.credits + 1);
    };
  }
  fail(reason) {
    if (!this.failed) {
      this.failed = true;
      this.port.postMessage({type:"capture_error",reason});
    }
    return false;
  }
  emit(sample) {
    const s = Math.max(-1, Math.min(1, Number.isFinite(sample) ? sample : 0));
    this.view.setInt16(this.offset * 2, s < 0 ? s * 32768 : s * 32767, true);
    if (++this.offset !== 320) return true;
    // Never silently delete frames, which would corrupt VAD timing.
    if (this.credits === 0) return this.fail("Capture consumer stalled");
    this.credits--;
    this.port.postMessage(this.frame, [this.frame]);
    this.frame = new ArrayBuffer(640);
    this.view = new DataView(this.frame);
    this.offset = 0;
    return true;
  }
  process(inputs) {
    if (this.failed) return false;
    if (!Number.isFinite(this.rate) || this.rate < 16000 || this.rate > 192000)
      return this.fail("Unsupported microphone sample rate");
    const channel = inputs[0]?.[0];
    if (!channel) return true;
    if (this.rate === 16000) {
      for (const sample of channel) if (!this.emit(sample)) return false;
      return true;
    }
    // Each input sample spans 16000 integer time units; each output sample
    // spans rate units. Integer phase avoids cumulative drift at 44.1 kHz.
    for (const raw of channel) {
      const sample = Number.isFinite(raw) ? raw : 0;
      let span = 16000;
      while (span > 0) {
        const take = Math.min(span, this.remaining);
        this.sum += sample * take;
        span -= take;
        this.remaining -= take;
        if (this.remaining === 0) {
          if (!this.emit(this.sum / this.rate)) return false;
          this.remaining = this.rate;
          this.sum = 0;
        }
      }
    }
    return true;
  }
}
registerProcessor("swar-capture", SwarCapture);
