# ZParty Native

Rust desktop preview for macOS and Windows. GPUI draws the interface. WebRTC and Opus carry voice and stereo audio directly between clients.

## Try it

Run `cargo run --locked --manifest-path native/Cargo.toml` from the repository root with stable Rust, CMake and the platform build tools. On macOS use Xcode. On Windows use the MSVC toolchain and Windows SDK.

- Choose a channel to host it. A local signalling service starts on `127.0.0.1:8787` if needed and stops with the host. A second client on the same machine can join with the copied code.
- For different machines, enter the same secure WebSocket address in both clients’ settings before joining. Use the [Rust server](../engine/README.md) to serve the web client at that address. The public GitHub Pages client uses a different signalling network.
- The microphone starts muted. Use headphones. Select **Пати** for an instrument or stereo loopback input. Other participants choose **Слушать**. Devices must support 48 kHz.

This preview supports guest names, password-protected rooms, text chat, local voice processing and independent stereo broadcasts. Use the [current client](../README.md) for screen sharing, camera, media chat and saved profiles.

## Tests

`cargo test --locked --manifest-path native/Cargo.toml` checks room admission, chat, disconnection and direct Opus playback with a synthetic source. For the browser interoperability test, build the website with `npm ci && npm run build`, then run `cargo test --locked --manifest-path native/Cargo.toml --lib browser_to_native -- --ignored` with Chrome installed.
