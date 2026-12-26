#!/usr/bin/env node
// Рисунки стикеров design/stickers/*.svg → apps/web/public/stickers/*.png: одни и те же для сайта и приложений Apple.
//   node tools/stickers.mjs
import { mkdirSync, readFileSync, readdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright-core'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const from = join(root, 'design/stickers')
const to = join(root, 'apps/web/public/stickers')
mkdirSync(to, { recursive: true })
const browser = await chromium.launch({ channel: 'chrome' })
const page = await browser.newPage({ viewport: { width: 512, height: 512 } })
for (const f of readdirSync(from).filter(f => f.endsWith('.svg'))) {
  await page.setContent(`<style>body{margin:0}svg{display:block}</style>${readFileSync(join(from, f), 'utf8')}`)
  await page.screenshot({ path: join(to, f.replace('.svg', '.png')), omitBackground: true })
}
await browser.close()
