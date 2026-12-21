import { GtcrnProcessor, loadGtcrnModule, FRAME_SIZE_48K } from '@sapphi-red/gtcrn-wasm'

declare const sampleRate: number
declare class AudioWorkletProcessor {
  readonly port: MessagePort
}
declare function registerProcessor(name: string, ctor: typeof VoiceProcessor): void
type Dsp = {
  memory: WebAssembly.Memory
  init(neural: boolean, strength: number, studio: boolean): number
  render(size: number, strength: number, studio: boolean): void
}
type Options = { binary?: ArrayBuffer; dsp: ArrayBuffer; studio: boolean; strength: number }
// AudioWorklet is the browser's real-time entry point. Copy one render quantum
// across the boundary, never send PCM through the UI thread or Tauri IPC.
class VoiceProcessor extends AudioWorkletProcessor {
  private model?: GtcrnProcessor
  private stopped = false
  private samples?: Float32Array
  private dsp?: Dsp
  private options: Options
  constructor({ processorOptions }: { processorOptions: Options }) {
    super()
    this.options = processorOptions
    this.port.onmessage = ({ data }) => {
      if (data === 'stop') {
        this.stopped = true
        this.model?.destroy()
        this.model = undefined
      } else if (typeof data === 'boolean') this.options.studio = data
      else if (data?.strength) this.options.strength = data.strength
    }
    void this.start()
  }
  private async start() {
    try {
      const { dsp, binary, studio, strength } = this.options
      if (sampleRate !== 48000 || FRAME_SIZE_48K !== 768) throw Error()
      let input: Float32Array | undefined, clean: Float32Array | undefined
      const { instance } = await WebAssembly.instantiate(dsp, {
        model: {
          process: (i: number, o: number, n: number) => {
            input ??= new Float32Array(engine.memory.buffer, i, n)
            clean ??= new Float32Array(engine.memory.buffer, o, n)
            clean.set(this.model!.process(input))
          },
        },
      })
      const engine = instance.exports as unknown as Dsp
      if (binary) {
        const mod = await loadGtcrnModule({ wasmBinary: binary, locateFile: (path) => path })
        if (this.stopped) return
        this.model = new GtcrnProcessor(mod, { sampleRate: 48000 })
      }
      if (this.stopped) return
      const ptr = engine.init(!!binary, strength, studio)
      this.samples = new Float32Array(engine.memory.buffer, ptr, 1024)
      this.dsp = engine
      this.port.postMessage('ready')
    } catch {
      this.port.postMessage('unavailable')
    }
  }
  process(inputs: Float32Array[][], outputs: Float32Array[][]) {
    if (this.stopped) return false
    const source = inputs[0]?.[0],
      out = outputs[0]?.[0],
      block = this.samples
    if (!out || !block || !this.dsp) return true
    for (let i = 0; i < out.length; i += block.length) {
      const size = Math.min(out.length - i, block.length)
      if (!source) block.fill(0, 0, size)
      else block.set(source.length === size ? source : source.subarray(i, i + size))
      this.dsp.render(size, this.options.strength, this.options.studio)
      for (let j = 0; j < size; j++) out[i + j] = block[j]
    }
    return true
  }
}
registerProcessor('zparty-voice', VoiceProcessor)
