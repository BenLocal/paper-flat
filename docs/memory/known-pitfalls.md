# 已知坑

> 排查过的非显然问题：真机渲染、opencv-no-c 性能、开发者工具与 VisionKit 的限制。

- 2026-11 真机上图片发深蓝 → wasm 内存增长后旧的内存视图失效，wx-wasm-bindgen 已修；再出现先检查 `miniprogram/pkg` 是否用最新 wx-wasm-bindgen 生成。
- 2026-11-28 opencv-no-c 的 `warp_perspective` 处理一张图 339ms、`cvt_color` 转 Lab 23ms（480 像素图）、全尺寸 `dilate` 约 70ms → 都是逐像素参考实现 → 自写采样循环 / 手算 YCrCb / 缩小后再 dilate，见 `code-checklist.md` 第 5 条。
- 2026-11-28 同一张 w2 照片，PIL 解码和 zune-jpeg 解码的像素有细微差别，曾让找边在两种解码下结果不同 → 找边参数要在两种解码下都验证（scratch harness 用 PIL，`cargo test` 用 zune）。
- 2026-11-28 VisionKit 在开发者工具里不可用，e2e 只显示 `ocr: unsupported`；图片里没有文字时 VisionKit 不发任何事件，只能靠超时判断（`utils/ocr.js` 的 `OCR_TIMEOUT`）。
- 2026-11-28 w2 真机识别一直超时 → 传给 `runOCR` 的是全尺寸页面（长边约 2000 像素），VisionKit 不回应 → 先缩到长边 1280 后真机识别正常（`index.js` 的 `OCR_SIDE`）。具体尺寸上限官方文档没查到。
- 2026-11-28 VisionKit 的 `updateAnchors` 不标明对应哪次 `runOCR`：超时后马上发新请求，旧请求晚到的结果会被当成新请求的（曾经的分段识别就这样错位）→ `utils/ocr.js` 改成同一时间只有一个请求，超时后仍等原请求的结果（`onLate`）。用户反馈「经常超时，微信聊天里的提取文字很快」：后者是否走同一个本地引擎未知（待验证），真实耗时看结果页的识别信息。
- 2026-11-28 git-commit 检查脚本会用默认 prettier 把 `index.js` 整文件改成双引号加分号 → 仓库无 prettier 配置，丢弃这类改动，保持单引号无分号。
- 2026-11-28 iPhone 上 wasm 比开发者工具慢 10～20 倍（同一张图：找边 206→2131ms、拉平 137→1763ms、增强 63→1289ms），各步骤同比例变慢 → 推测 iOS 微信解释执行 wasm（待验证，官方文档没写）→ 已把读图长边降到 1600、找边降到 360、拉直工作图降到 600；再要提速考虑把拉平和增强放到 WebGL。
- 2026-11-28 w2 左上角（卷起）找边结果比真实位置 (120, 467) 偏左 50～90 像素，480 和 360 都有；之前测试期望值是照着检测输出填的，没发现。现在 `photo_sheet_on_sunlit_mat` 单独给这个角放宽到 100，修好后收紧。教训：照片测试的期望值要对着照片标，不要抄检测输出。
- 2026-11-28 iPhone 上部分照片（如 w3）送进 VisionKit 后无任何事件、识别必超时，简单图片 0.1 秒内正常；官方 demo 同样有问题（miniprogram-demo#199）。实验数据、已排除的原因和未验证项见 `docs/visionkit-ocr-timeout.md`。
- 2026-11-28 automator 真机调试：连续结束/重启脚本后 `remote()` 会卡住或报 `Connection closed` / `timeout waiting for automator response` → `cli quit` 后 `pkill -f wechatwebdevtools`、重新打开等 25 秒再跑；`evaluate` 默认约 10 秒没响应就报错，耗时的调用要在小程序里异步跑、外面轮询结果。
