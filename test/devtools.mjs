// Runs the scanner on the built-in sample photo in WeChat DevTools through
// miniprogram-automator: find the page (which flattens it straight away), switch filters,
// redraw fixed text lines in print, export. VisionKit OCR does not run in DevTools, so the
// recognition itself is checked on a phone.
//
// Usage: WECHAT_DEVTOOLS_CLI=/path/to/cli node devtools.mjs
// DevTools must be logged in, with 设置 → 安全设置 → 服务端口 enabled.
import assert from 'node:assert/strict'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import automator from 'miniprogram-automator'

const cliPath = process.env.WECHAT_DEVTOOLS_CLI || '/Applications/wechatwebdevtools.app/Contents/MacOS/cli'
const projectPath = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../miniprogram')
// Corners are found on a 480 px copy of the 1200x1600 sample and pulled 1% towards the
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
  const page = await mp.reLaunch('/pages/index/index')
  mp.on('exception', (e) => console.error('[mini program exception]', e.message))
  await waitForData(page, (d) => d.ready || /失败/.test(d.status))
  assert.equal((await page.data()).ready, true, (await page.data()).status)

  await call(mp, 'onSample')
  // A found edge skips the editor and goes straight to the result.
  const result = await waitForData(page, (d) => d.stage === 'result' && !d.busy && d.timings.includes('拉平'))
  console.log('detect:', { found: result.found })
  console.log('  found:', result.quad)
  console.log('  truth:', result.sampleCorners)
  assert.equal(result.found, true, result.status)
  result.quad.forEach((v, i) => {
    assert.ok(Math.abs(v - result.sampleCorners[i]) <= CORNER_TOLERANCE, `corner value ${i}: ${v} vs ${result.sampleCorners[i]}`)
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
    { text: '纸平 · 本地文档扫描', box: [[60, 60], [500, 60], [500, 130], [60, 130]] },
    { text: 'The quick brown fox', box: [[60, 600], [600, 600], [600, 650], [60, 650]] },
  ])
  const printed = await waitForData(page, (d) => d.ocr === 'done' && d.hasBoxes)
  assert.equal(printed.ocrCount, 2)
  await call(mp, 'onPrintedChange', { detail: { value: true } })
  await waitForData(page, (d) => d.printed)

  const file = await call(mp, 'exportFile')
  console.log('exported:', file)
  assert.match(String(file), /\.jpe?g$/)

  console.log('OK')
} finally {
  // Don't let a failing close hide the test's own error.
  await mp.close().catch((e) => console.warn('close:', e.message))
}
