import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { initSync, Sources } from '../src/generated/zparty_client.js'

initSync({ module: readFileSync(new URL('../src/generated/zparty_client_bg.wasm', import.meta.url)) })

// Controlled platform tracks let permission prompts settle in any order.
globalThis.MediaStreamTrack = class {
  readyState = 'live'
  enabled = true
  constructor(kind, deviceId) {
    this.kind = kind
    this.deviceId = deviceId
  }
  getSettings() {
    return { deviceId: this.deviceId, width: 1920, height: 1080 }
  }
  stop() {
    this.readyState = 'ended'
  }
}
globalThis.MediaStream = class {
  constructor(...tracks) {
    this.tracks = tracks
  }
  getTracks() {
    return this.tracks
  }
  getAudioTracks() {
    return this.tracks.filter((t) => t.kind === 'audio')
  }
  getVideoTracks() {
    return this.tracks.filter((t) => t.kind === 'video')
  }
}
function devices(microphone) {
  return new Sources({
    changed() {},
    notice() {},
    watch() {},
    computer() {},
    microphone,
    deviceOf: (t) => t.deviceId,
    disposeTrack: (t) => t.stop(),
  })
}
test('permission after leave disposes the late microphone without reopening a call', async () => {
  const request = Promise.withResolvers()
  const started = Promise.withResolvers()
  const devicesUnderTest = devices(() => {
    started.resolve()
    return request.promise
  })
  const track = new MediaStreamTrack('audio', 'mic')
  const result = devicesUnderTest.start('mic', devicesUnderTest.begin('mic'), {})
  await started.promise
  devicesUnderTest.clear()
  request.resolve(new MediaStream(track))
  await result
  assert.equal(track.readyState, 'ended')
  assert.deepEqual(devicesUnderTest.tracks, {})
})
test('screen audio stops with video and leaves rehearsal, mic and camera alone', async () => {
  const mic = new MediaStreamTrack('audio', 'mic')
  const camera = new MediaStreamTrack('video', 'cam')
  const music = new MediaStreamTrack('audio', 'guitar')
  const video = new MediaStreamTrack('video', 'screen')
  const sound = new MediaStreamTrack('audio', 'computer')
  const capture = devices()
  capture.adopt({ mic, camera })
  capture.monitor(true)
  capture.gate(true)
  assert.equal(mic.enabled, false)
  capture.monitor(false)
  assert.equal(mic.enabled, true)
  await capture.start('music', capture.begin('music'), {}, new MediaStream(music))
  await capture.start(
    'screen',
    capture.begin('screen'),
    { system: true, fps: 60, resolution: 1080 },
    new MediaStream(video, sound),
  )
  assert.deepEqual(capture.tracks, { mic, camera, music, screen: video, system: sound })
  capture.stop('screen')
  assert.equal(video.readyState, 'ended')
  assert.equal(sound.readyState, 'ended')
  for (const t of [music, mic, camera]) assert.equal(t.readyState, 'live')
  capture.clear()
  for (const t of [music, mic, camera]) assert.equal(t.readyState, 'ended')
})
