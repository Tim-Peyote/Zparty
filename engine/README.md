# ZParty server

The Rust server hosts the browser client and carries room events over WebSocket. The room owner checks invitations and passwords. The server routes chat, participant updates, subscriptions, SDP and ICE. Rooms close when the owner leaves. Profiles remain local to each client.

## Run locally

Download the Linux x64 server archive from [Releases](https://github.com/Tim-Peyote/Zparty/releases), unpack it and run `./zparty-server` beside `dist/`. Open [localhost:8787](http://127.0.0.1:8787/) in two browsers. Create a room in one and open its invitation in the other.

To build from source, run these commands from the repository root with Node 22 and stable Rust.

```sh
rustup target add wasm32-unknown-unknown
npm ci
npm run build
npm run server
```

## Deploy

Keep the default listen address `127.0.0.1:8787` behind a TLS reverse proxy. Forward the site root and WebSocket upgrades at `/ws`. Check `GET /health` for `ok`. Set `ZPARTY_LISTEN` and `ZPARTY_DIST` to change the bind address or static directory. Serve only the built client directory. Use HTTPS for browser capture outside localhost.

The bundled website connects to its own server. To build desktop and static web clients for the same deployment, set `VITE_SIGNAL_URL=wss://your-host/ws` and `VITE_PUBLIC_URL=https://your-host/` in the build environment. The GitHub workflows read these repository variables. Rebuild both clients together. Without a configured endpoint the standalone desktop and GitHub Pages clients host room state locally and use PeerJS Cloud for signalling.

On GitHub Pages, **Настройки → Сервер** selects a trusted WSS address for new rooms in this tab. The default is PeerJS. Server addresses are never taken from invite links. The native GPUI preview accepts the same WSS address.

Media travels directly between peers. The server has no SFU, TURN relay or account service. Restrictive networks can prevent direct connections. Each additional viewer uses publisher upload bandwidth. The server can read room events and chat while the room is open.

## Test

```sh
cargo test --locked --workspace --manifest-path engine/Cargo.toml
npm test
npm run test:server
```

The browser tests use Google Chrome locally or Playwright Chromium in CI. The server test starts a temporary loopback listener and runs the multi-client call against the production web build.
