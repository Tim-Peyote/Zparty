import { GtcrnProcessor, loadGtcrnModule, FRAME_SIZE_48K } from '@sapphi-red/gtcrn-wasm'

declare const sampleRate: number
declare class AudioWorkletProcessor {
  readonly port: MessagePort
}
declare function registerProcessor(name: string, ctor: typeof VoiceProcessor): void

// All coefficients are fixed at 48 kHz. Direct-form II transposed biquads.
function filter(hz: number, q: number, db?: number) {
  const w = (2 * Math.PI * hz) / 48000,
    c = Math.cos(w),
    alpha = Math.sin(w) / (2 * q)
  const peak = db !== undefined,
    A = 10 ** ((db ?? 0) / 40)
  const a0 = 1 + alpha / A,
    a1 = (-2 * c) / a0,
    a2 = (1 - alpha / A) / a0
  const b0 = (peak ? 1 + alpha * A : (1 + c) / 2) / a0
  const b1 = peak ? a1 : -(1 + c) / a0
  const b2 = peak ? (1 - alpha * A) / a0 : b0
  let z1 = 0,
    z2 = 0
  return (x: number) => {
    const y = b0 * x + z1
    z1 = b1 * x - a1 * y + z2
    z2 = b2 * x - a2 * y
    return y
  }
}
const follow = (ms: number) => 1 - Math.exp(-1 / (48 * ms))
const attack = follow(5),
  release = follow(115),
  fast = follow(1),
  slow = follow(55)
class Studio {
  private highPass = filter(75, Math.SQRT1_2)
  private warmth = filter(145, 0.82, 1.8)
  private mud = filter(320, 1.1, -2.4)
  private presence = filter(3250, 0.85, 2.1)
  private sibilance = filter(4900, 0.707)
  private env = 0
  private hiss = 0
  process(sample: number) {
    let x = this.presence(this.mud(this.warmth(this.highPass(sample))))
    // Only reduce the high band during strong sibilants.
    const high = this.sibilance(x)
    this.hiss += (Math.abs(high) - this.hiss) * (Math.abs(high) > this.hiss ? fast : slow)
    x -= high * Math.min(0.55, Math.max(0, (this.hiss - 0.023) * 7))
    // 3:1 compression above -18 dBFS, 4 dB makeup, soft ceiling below -1 dBFS.
    const level = Math.abs(x)
    this.env += (level - this.env) * (level > this.env ? attack : release)
    const gain = this.env > 0.126 ? Math.pow(0.126 / this.env, 2 / 3) : 1
    const y = x * gain * 1.585
    return Math.abs(y) < 0.72 ? y : Math.sign(y) * (0.72 + 0.16 * Math.tanh((Math.abs(y) - 0.72) / 0.16))
  }
}
// GTCRN 0.0.3 at 48 kHz delays the signal by 890 samples (STFT + resampling).
// Align the bypass with that delay and the additional worklet frame before
// blending, otherwise a partial mix produces a hollow, doubled voice.
const modelDelay = 890
const mixFor = (strength: number) => (strength === 1 ? 0.68 : strength === 2 ? 0.92 : 1)
class VoiceProcessor extends AudioWorkletProcessor {
  private model?: GtcrnProcessor
  private input = new Float32Array(FRAME_SIZE_48K)
  private rendered = new Float32Array(FRAME_SIZE_48K)
  private cursor = 0
  private dry = new Float32Array(FRAME_SIZE_48K + modelDelay)
  private dryIndex = 0
  private suppression = 1
  private desiredSuppression = 1
  private studio = new Studio()
  private mix = 0
  private target = 0
  private stopped = false
  constructor({
    processorOptions,
  }: {
    processorOptions: { binary?: ArrayBuffer; studio: boolean; strength: number }
  }) {
    super()
    this.desiredSuppression = this.suppression = mixFor(processorOptions.strength)
    this.target = this.mix = Number(processorOptions.studio)
    this.port.onmessage = ({ data }) => {
      if (data === 'stop') {
        this.stopped = true
        this.model?.destroy()
        this.model = undefined
      } else if (typeof data === 'boolean') this.target = Number(data)
      else if (data?.strength) this.desiredSuppression = mixFor(data.strength)
    }
    void this.start(processorOptions.binary)
  }
  private async start(binary?: ArrayBuffer) {
    try {
      if (sampleRate !== 48000) throw Error()
      if (binary) {
        const mod = await loadGtcrnModule({ wasmBinary: binary, locateFile: (path) => path })
        if (this.stopped) return
        this.model = new GtcrnProcessor(mod, { sampleRate: 48000 })
      }
      this.port.postMessage('ready')
    } catch {
      this.port.postMessage('unavailable')
    }
  }
  process(inputs: Float32Array[][], outputs: Float32Array[][]) {
    if (this.stopped) return false
    const source = inputs[0]?.[0],
      out = outputs[0]?.[0]
    if (!out) return true
    for (let i = 0; i < out.length; i++) {
      let x = source?.[i] ?? 0
      if (this.model) {
        // Feed one continuous frame even when render quanta change size.
        this.input[this.cursor] = x
        const dry = this.dry[this.dryIndex]
        this.dry[this.dryIndex] = x
        if (++this.dryIndex === this.dry.length) this.dryIndex = 0
        const delta = this.desiredSuppression - this.suppression
        this.suppression += Math.max(-1 / 1024, Math.min(1 / 1024, delta))
        x = dry + (this.rendered[this.cursor] - dry) * this.suppression
        if (++this.cursor === FRAME_SIZE_48K) {
          this.rendered.set(this.model.process(this.input))
          this.cursor = 0
        }
      }
      if (this.target !== this.mix) this.mix += Math.sign(this.target - this.mix) / 512
      if (this.mix) x += (this.studio.process(x) - x) * this.mix
      out[i] = Number.isFinite(x) ? Math.max(-1, Math.min(1, x)) : 0
    }
    return true
  }
}
registerProcessor('zparty-voice', VoiceProcessor)
