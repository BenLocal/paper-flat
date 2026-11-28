// Runs the scanner on a drawn test photo (sample.mjs) in WeChat DevTools through
// miniprogram-automator: open it from the home page, find the page on the scan page (which
// flattens it straight away), switch filters, redraw fixed text lines in print, export, and
// go back to the home page. VisionKit OCR does not run in DevTools, so the
// recognition itself is checked on a phone.
//
// Usage: WECHAT_DEVTOOLS_CLI=/path/to/cli node devtools.mjs
// DevTools must be logged in, with 设置 → 安全设置 → 服务端口 enabled.
import assert from 'node:assert/strict'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import automator from 'miniprogram-automator'
import { drawSample } from './sample.mjs'

const cliPath = process.env.WECHAT_DEVTOOLS_CLI || '/Applications/wechatwebdevtools.app/Contents/MacOS/cli'
const projectPath = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../miniprogram')
// Corners are found on a 360 px copy of the 1200x1600 sample and pulled 1% towards the
// centre (see crate/src/detect.rs), so they land up to ~20 px inside the true ones.
const CORNER_TOLERANCE = 25

async function waitForData(page, predicate, timeout = 20000) {
  const deadline = Date.now() + timeout
  let data = await page.data()
  while (!predicate(data) && Date.now() < deadline) {
    await page.waitFor(300)
    data = await page.data()
  }
  assert.ok(predicate(data), `timed out, page data: ${JSON.stringify(data)}`)
  return data
}

// Calls a method of the current page inside the mini program. page.callMethod fails with
// "No context found for objectId" in DevTools 2.02.2611252, evaluate does not.
function call(mp, method, ...args) {
  return mp.evaluate(
    (name, params) => {
      const pages = getCurrentPages()
      return pages[pages.length - 1][name](...params)
    },
    method,
    args,
  )
}

const mp = await automator.launch({ cliPath, projectPath, timeout: 120000, trustProject: true })
try {
  const home = await mp.reLaunch('/pages/index/index')
  mp.on('exception', (e) => console.error('[mini program exception]', e.message))
  await waitForData(home, (d) => d.ready || /失败/.test(d.status))
  assert.equal((await home.data()).ready, true, (await home.data()).status)

  // Draw the photo inside the mini program and open it as if it had been picked.
  const truth = (
    await mp.evaluate(`function () {
      const sample = (${drawSample})()
      const pages = getCurrentPages()
      pages[pages.length - 1].open(() => sample)
      return sample.corners
    }`)
  ).map(Math.round)
  // The home page opens the scan page on the image.
  let page = await mp.currentPage()
  for (let i = 0; i < 20 && page.path !== 'pages/scan/scan'; i++) {
    await home.waitFor(300)
    page = await mp.currentPage()
  }
  assert.equal(page.path, 'pages/scan/scan')
  // A found edge skips the editor and goes straight to the result.
  const result = await waitForData(page, (d) => d.stage === 'result' && !d.busy && d.timings.includes('拉平'))
  console.log('detect:', { found: result.found })
  console.log('  found:', result.quad)
  console.log('  truth:', truth)
  assert.equal(result.found, true, result.status)
  result.quad.forEach((v, i) => {
    assert.ok(Math.abs(v - truth[i]) <= CORNER_TOLERANCE, `corner value ${i}: ${v} vs ${truth[i]}`)
  })
  console.log('flatten:', { size: result.resultSize, timings: result.timings })
  const [w, h] = result.resultSize.split('×').map(Number)
  assert.ok(Math.abs(w - 840) < 30 && Math.abs(h - 1180) < 30, `flattened size ${result.resultSize}`)

  for (const mode of ['bw', 'gray', 'original', 'enhance']) {
    await call(mp, 'changeMode', mode)
    const d = await waitForData(page, (x) => x.mode === mode && !x.busy)
    console.log(`mode ${mode}:`, d.timings)
    assert.doesNotMatch(d.status, /失败/)
  }

  const ocr = await waitForData(page, (d) => d.ocr !== 'idle' && d.ocr !== 'running')
  console.log('ocr:', ocr.ocr)

  // Lines as VisionKit would report them, then the printed redraw over them.
  await call(mp, 'applyOcr', [
    { text: '文档扫描 · 本地处理', box: [[60, 60], [500, 60], [500, 130], [60, 130]] },
    { text: 'The quick brown fox', box: [[60, 600], [600, 600], [600, 650], [60, 650]] },
  ])
  const printed = await waitForData(page, (d) => d.ocr === 'done' && d.hasBoxes)
  assert.equal(printed.ocrCount, 2)
  await call(mp, 'onPrintedChange', { detail: { value: true } })
  await waitForData(page, (d) => d.printed)

  const file = await call(mp, 'exportFile')
  console.log('exported:', file)
  assert.match(String(file), /\.jpe?g$/)

  // 「扫描下一张」 goes back to the home page, like the back button and gesture.
  await call(mp, 'onRestart')
  await home.waitFor(800)
  const back = await mp.currentPage()
  console.log('back to:', back.path)
  assert.equal(back.path, 'pages/index/index')

  console.log('OK')
} finally {
  // Don't let a failing close hide the test's own error.
  await mp.close().catch((e) => console.warn('close:', e.message))
}
