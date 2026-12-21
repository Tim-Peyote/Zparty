import { test } from 'node:test'
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'
// Exercise the real WASM sizing function and the browser's CSS rounding,
// separately from the end-to-end tests with live media and chat.
test('gallery preserves video aspect ratios and does not overlap tiles', async (t) => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.close())
  await server.listen()
  const browser = await chromium.launch({ channel: process.env.CI ? undefined : 'chrome' })
  t.after(() => browser.close())
  const page = await browser.newPage({ viewport: { width: 1180, height: 760 } })
  await page.goto(server.resolvedUrls.local[0])
  await page.getByLabel('Имя в канале').waitFor()
  const result = await page.evaluate(async () => {
    const { fit_gallery } = await import('/src/generated/zparty_client.js')
    const root = document.createElement('div')
    root.style.cssText = 'position:fixed;inset:0 auto auto 0'
    document.body.append(root)
    let checks = 0
    for (const [w, h] of [
      [3432.25, 1440],
      [3840, 2160],
      [2570, 1020],
      [935.25, 500.75],
      [580, 390],
      [345, 602],
      [615, 178],
      [304, 296],
    ]) {
      for (const count of [1, 2, 3, 4, 5, 7, 9, 16, 24, 49]) {
        for (const aspect of [0, 16 / 9, 21 / 9, 4 / 3, 9 / 16]) {
          root.className = 'people ' + (aspect ? 'focus' : 'grid')
          root.dataset.count = count
          root.style.setProperty('--thumbs', Math.max(1, count - 1))
          root.style.width = w + 'px'
          root.style.height = h + 'px'
          root.innerHTML =
            '<div class="stage ' +
            (aspect ? 'featured' : '') +
            '"></div>' +
            '<div class="person"></div>'.repeat(count - 1)
          fit_gallery(root, count, true, aspect)
          const first = root.firstElementChild.getBoundingClientRect()
          const items = [...root.children].map((c) => c.getBoundingClientRect())
          const valid = items.every(
            (r, i) =>
              Math.abs(r.width / r.height - ((i === 0 && aspect) || 16 / 9)) < 0.01 &&
              items
                .slice(i + 1)
                .every(
                  (q) =>
                    r.right <= q.left + 1 ||
                    r.left >= q.right - 1 ||
                    r.top >= q.bottom - 1 ||
                    r.bottom <= q.top + 1,
                ),
          )
          if (!valid || first.width > w + 1 || (aspect && first.height > h + 1))
            throw Error(JSON.stringify({ w, h, count, aspect, items: items.slice(0, 3) }))
          checks++
        }
      }
    }
    return checks
  })
  assert.equal(result, 400)
})
