# ZParty Native

Rust desktop preview for macOS and Windows. GPUI draws the interface. WebRTC carries Opus audio and H.264 video directly between clients.

## Try it

Run `cargo run --locked --manifest-path native/Cargo.toml` from the repository root with stable Rust, CMake and the platform build tools. On macOS use Xcode. On Windows use the MSVC toolchain and Windows SDK.

- Choose a channel to host it. A local signalling service starts on `127.0.0.1:8787` if needed and stops with the host. A second client on the same machine can join with the copied code.
- For different machines, enter the same secure WebSocket address in both clients’ settings before joining. Use the [Rust server](../engine/README.md) to serve the web client at that address. On [GitHub Pages](https://tim-peyote.github.io/Zparty/), open **Настройки → Сервер** in that tab and set the same address before joining by code. Leave it empty for PeerJS.
- The microphone and camera start off. Check both in the lobby before joining. Use headphones. Select **Пати** for an instrument or stereo loopback input. Other participants choose **Слушать**. Devices must support 48 kHz.
- Select **Трансляция**, choose a window or display, resolution and 30 or 60 FPS. Choose a loopback input for sound, review the still preview and click **Начать показ**. On macOS, allow screen recording in System Settings. Only people who choose **Смотреть** receive video and its paired sound. **Пати** remains independent.

This preview supports guest names, password-protected rooms, text chat and local voice processing. Use the [current client](../README.md) for media chat and saved profiles. Capture uses XCap and software H.264. Actual frame rate depends on capture speed, CPU and upload bandwidth. System audio requires a loopback input. There is no built-in echo cancellation in Native.

## Tests

`cargo test --locked --manifest-path native/Cargo.toml` checks room admission, chat, disconnection and direct Opus playback with a synthetic source. For the browser interoperability test, build the website with `npm ci && npm run build`, then run `cargo test --locked --manifest-path native/Cargo.toml --lib browser_to_native -- --ignored` with Chrome installed. Set `ZPARTY_STATIC_URL` to a running static build to test manual server selection and the same media flows from a different origin. The test uses synthetic audio and video and checks concurrent camera and screen tracks in both directions.

For offscreen UI checks on macOS, set `ZPARTY_PREVIEW_DIR` to an output directory and run `cargo run --locked --manifest-path native/Cargo.toml --features preview`.
