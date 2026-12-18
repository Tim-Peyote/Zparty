# ZParty

Voice, video, screen sharing and live music in one room for up to six people.

[Open in browser](https://tim-peyote.github.io/Zparty/) · [Windows x64](https://github.com/Tim-Peyote/Zparty/releases/download/v0.1.0-alpha.4/ZParty-Windows-x64.exe) · [macOS Apple silicon](https://github.com/Tim-Peyote/Zparty/releases/download/v0.1.0-alpha.4/ZParty-mac-arm64.dmg) · [macOS Intel](https://github.com/Tim-Peyote/Zparty/releases/download/v0.1.0-alpha.4/ZParty-mac-x64.dmg)

**Alpha** · Windows installers are unsigned. macOS builds are not notarized.

## In a room

- Invite people by link or code. The room closes when the host leaves.
- Share a game window or an entire display at 30 or 60 fps. Viewers opt in to video and sound together.
- Stream an instrument or a DAW through a loopback input. Each listener can mix multiple performers.
- Switch between grid and focus, or pin a camera or stream. Your layout stays local.

Screen audio depends on the platform and selected source. Resolution and frame rate adapt to available bandwidth and hardware. Profiles are stored on the device.

## Development

Requires Node.js 22, Rust and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm ci
npm run dev    # Browser
npm start      # Desktop
npm run dist   # Installer
```

Media travels directly between peers over WebRTC. PeerJS Cloud handles signaling.
