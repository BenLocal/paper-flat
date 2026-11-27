// Draws a test photo: a slightly rotated sheet of paper with text on a dark desk, with a
// shadow across one side. Returns its pixels and the sheet's true corners, so the test can
// check edge detection.
//
// The test sends this function's source into the mini program (mp.evaluate), so it must not
// use anything from outside its own body.

export function drawSample() {
  const WIDTH = 1200
  const HEIGHT = 1600
  const PAGE_W = 840
  const PAGE_H = 1180
  const ANGLE = -0.12

  const LINES = [
    '文档扫描 · 本地处理',
    '',
    '找边、拉平、增强都在 WebAssembly 里完成，',
    '图片不离开手机，不需要服务器。',
    '',
    '1. 拍一张文档照片',
    '2. 拖动四个角对齐边缘',
    '3. 点「拉平」做透视矫正',
    '4. 选择增强模式后保存到相册',
    '',
    'The quick brown fox jumps over the lazy dog.',
    '0123456789 ABCDEFGHIJKLMN',
  ]

  const canvas = wx.createOffscreenCanvas({ type: '2d', width: WIDTH, height: HEIGHT })
  const ctx = canvas.getContext('2d')

  const desk = ctx.createLinearGradient(0, 0, WIDTH, HEIGHT)
  desk.addColorStop(0, '#4a3a2c')
  desk.addColorStop(1, '#2b211a')
  ctx.fillStyle = desk
  ctx.fillRect(0, 0, WIDTH, HEIGHT)

  const cx = WIDTH / 2
  const cy = HEIGHT / 2
  ctx.translate(cx, cy)
  ctx.rotate(ANGLE)
  ctx.fillStyle = '#f3f0e8'
  ctx.fillRect(-PAGE_W / 2, -PAGE_H / 2, PAGE_W, PAGE_H)

  ctx.fillStyle = '#222222'
  ctx.textBaseline = 'top'
  LINES.forEach((line, i) => {
    ctx.font = i === 0 ? 'bold 52px sans-serif' : '34px sans-serif'
    ctx.fillText(line, -PAGE_W / 2 + 70, -PAGE_H / 2 + 90 + i * 72)
  })

  // Uneven lighting: darker towards the right edge of the page.
  const shadow = ctx.createLinearGradient(-PAGE_W / 2, 0, PAGE_W / 2, 0)
  shadow.addColorStop(0, 'rgba(0,0,0,0)')
  shadow.addColorStop(1, 'rgba(0,0,0,0.35)')
  ctx.fillStyle = shadow
  ctx.fillRect(-PAGE_W / 2, -PAGE_H / 2, PAGE_W, PAGE_H)
  ctx.setTransform(1, 0, 0, 1, 0, 0)

  const cos = Math.cos(ANGLE)
  const sin = Math.sin(ANGLE)
  const corners = [
    [-PAGE_W / 2, -PAGE_H / 2],
    [PAGE_W / 2, -PAGE_H / 2],
    [PAGE_W / 2, PAGE_H / 2],
    [-PAGE_W / 2, PAGE_H / 2],
  ].flatMap(([x, y]) => [cx + x * cos - y * sin, cy + x * sin + y * cos])

  const { data } = ctx.getImageData(0, 0, WIDTH, HEIGHT)
  return { data, width: WIDTH, height: HEIGHT, corners }
}
