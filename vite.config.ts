import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import groups from 'unicode-emoji-json/data-by-group.json'

// Only ship the glyphs. No names or search index in the picker.
const emoji = groups.map((group) => group.emojis.map((item) => item.emoji))
export default defineConfig({
  base: './',
  // The worklet has no self.location. Keep import.meta.url in the WASM loader.
  worker: { format: 'es' },
  // Prebundle the worklet dependency before a first microphone grant.
  // Late Vite dependency discovery otherwise reloads a live dev call.
  optimizeDeps: { include: ['@sapphi-red/gtcrn-wasm'] },
  plugins: [react()],
  server: { watch: { ignored: ['**/engine/target/**', '**/src-tauri/target/**', '**/release/**'] } },
  define: { __EMOJI_GROUPS__: JSON.stringify(emoji) },
})
