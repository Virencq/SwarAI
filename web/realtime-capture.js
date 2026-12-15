// Local realtime capture. Request an exact 16 kHz AudioContext;
// fail explicitly rather than mislabel audio from unsupported devices.
class SwarCapture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.frame = new ArrayBuffer(640);
    this.view = new DataView(this.frame);
    this.offset = 0;
    this.credits = 0;
    this.port.onmessage = ({data}) => {
      if (data === "credit") this.credits = Math.min(4, this.credits + 1);
    };
  }
  process(inputs) {
    const channel = inputs[0]?.[0];
    if (!channel) return true;
    for (const sample of channel) {
      const s = Math.max(-1, Math.min(1, sample));
      this.view.setInt16(this.offset * 2, s < 0 ? s * 32768 : s * 32767, true);
      if (++this.offset === 320) {
        if (this.credits > 0) {
          this.credits--;
          this.port.postMessage(this.frame, [this.frame]);
          this.frame = new ArrayBuffer(640);
          this.view = new DataView(this.frame);
        }
        this.offset = 0;
      }
    }
    return true;
  }
}
registerProcessor("swar-capture", SwarCapture);
