import assert from 'node:assert/strict'

// Use the existing live call. Changing the viewport or the pinned feed must
// neither restart a player nor stretch the thumbnails to fill a row.
export async function checkLayout(page, label, mode, sizes) {
  const initial = page.viewportSize()
  try {
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height })
      await page.waitForTimeout(300)
      const result = await page.locator('.people').evaluate(async (root) => {
        const rect = (el) => {
          const { x, y, width: w, height: h } = el.getBoundingClientRect()
          return { x, y, w, h }
        }
        const items = [...root.children]
        const featured = root.querySelector('.featured')
        const main = featured && rect(featured)
        const video = featured?.querySelector('video:not([hidden])')
        const media = video?.videoHeight ? video.videoWidth / video.videoHeight : null
        const tiles = items.filter((el) => el !== featured).map(rect)
        const area = rect(root)
        root.scrollTo(root.scrollWidth, root.scrollHeight)
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        const scrolled = featured && rect(featured)
        root.scrollTo(0, 0)
        return {
          area,
          columns: Number(root.dataset.columns),
          chat: document.querySelector('.call > aside') && rect(document.querySelector('.call > aside')),
          main,
          media,
          tiles,
          scrolled,
          side: root.dataset.strip === 'right',
          overflow: document.documentElement.scrollWidth - innerWidth,
          fitted: [...root.querySelectorAll('video:not([hidden])')].every(
            (v) => getComputedStyle(v).objectFit === 'contain',
          ),
        }
      })
      const { main, tiles, area, media, scrolled, side } = result
      const msg = JSON.stringify({ label, width, height, ...result })
      assert.ok(result.fitted && result.overflow <= 1, msg)
      assert.equal(!!main, mode === 'focus', msg)
      if (result.chat)
        assert.ok(area.x + area.w <= result.chat.x + 1 || area.y + area.h <= result.chat.y + 1, msg)
      if (!main) assert.equal(tiles.filter((t) => Math.abs(t.y - tiles[0].y) < 1).length, result.columns, msg)
      if (main) {
        assert.ok(Math.abs(main.x - scrolled.x) < 1 && Math.abs(main.y - scrolled.y) < 1, msg)
        assert.ok(
          main.x >= area.x - 1 &&
            main.y >= area.y - 1 &&
            main.x + main.w <= area.x + area.w + 1 &&
            main.y + main.h <= area.y + area.h + 1,
          msg,
        )
        if (media) assert.ok(Math.abs(main.w / main.h - media) < 0.02, msg)
      }
      for (let i = 0; i < tiles.length; i++) {
        const t = tiles[i]
        assert.ok(t.w / t.h >= 1.49 && t.w / t.h <= 1.96, msg)
        assert.ok(Math.abs(t.w - tiles[0].w) < 1 && Math.abs(t.h - tiles[0].h) < 1, msg)
        if (main) assert.ok(side ? t.x >= main.x + main.w - 1 : t.y >= main.y + main.h - 1, msg)
        for (const other of tiles.slice(0, i)) {
          assert.ok(Math.abs(t.x - other.x) >= t.w - 1 || Math.abs(t.y - other.y) >= t.h - 1, msg)
        }
      }
      if (process.env.SHOTS)
        await page.screenshot({
          path: '/tmp/zparty-grid-' + label + '-' + width + '.png',
          animations: 'disabled',
        })
    }
  } finally {
    await page.setViewportSize(initial)
  }
}
