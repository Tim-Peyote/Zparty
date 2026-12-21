# ZParty desktop

Rust client for macOS 14+ and Windows x64. GPUI draws the interface. WebRTC carries Opus audio and H.264 video directly between participants.

## Run

From the repository root, run `cargo run --locked --manifest-path native/Cargo.toml` with stable Rust, CMake and the platform build tools. Use Xcode on macOS or MSVC and the Windows SDK on Windows.

- Join a channel and select **Пригласить**. Share the link with [browser users](https://tim-peyote.github.io/Zparty/), or paste the code or link into **Войти по коду**. Send any room password separately.
- New installations use PeerJS for discovery. Under **Настройки → Сервер**, choose **PeerJS** to clear a previous override, or use the same [WSS server](../engine/README.md) on every client. The local server option is for testing on one computer.
- Check the microphone and camera before joining. **Пати** broadcasts a stereo input independently of voice, camera and screen sharing. Listeners choose **Слушать**. Use headphones and a 48 kHz device.
- Under **Трансляция**, select a window or display, resolution, 30 or 60 FPS and an optional loopback input. Confirm the preview. Only viewers who choose **Смотреть** receive the display and its sound.
- In **Голос и звук**, select a push-to-talk shortcut under **Рация**. The shortcut is active while the microphone is enabled, including in other apps. Screen audio and **Пати** remain independent.
- Profiles are encrypted on this device. A signature identifies the local key in a room. Logins are not globally reserved or synced.
- Chat accepts emoji and GIPHY links. In-app GIF search requires `VITE_GIPHY_API_KEY` at build time or `ZPARTY_GIPHY_API_KEY` at runtime. Without a key, search opens GIPHY in the browser.

Capture uses XCap and software H.264. Frame rate depends on capture speed, CPU and upload bandwidth. System audio requires a loopback input. Native voice uses RNNoise and optional studio processing. Native echo cancellation and a TURN relay are not included.

## Updating from alpha.15

The desktop client reads saved channel names on first launch. Local WebView profiles stay in the old storage. Create a desktop profile or join as a guest. Browser profiles are unchanged.

## Verify

Run `cargo test --locked --manifest-path native/Cargo.toml`. After `npm ci && npm run build`, use Chrome and `node native/tests/peer.mjs` to test both hosting directions against a local PeerServer. Add `--public` to test the published site and PeerJS Cloud. The tests use synthetic devices.

For the Rust signalling server, run `cargo test --locked --manifest-path native/Cargo.toml --lib browser_to_native -- --ignored`. Set `ZPARTY_STATIC_URL` to test a separately hosted browser build.

For offscreen UI checks on macOS, set `ZPARTY_PREVIEW_DIR` to an output directory and run `cargo run --locked --manifest-path native/Cargo.toml --features preview`.
