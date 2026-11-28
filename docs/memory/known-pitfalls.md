# 已知坑

> 排查过的非显然问题：真机渲染、opencv-no-c 性能、开发者工具与 VisionKit 的限制。

- 2026-11 真机上图片发深蓝 → wasm 内存增长后旧的内存视图失效，wx-wasm-bindgen 已修；再出现先检查 `miniprogram/pkg` 是否用最新 wx-wasm-bindgen 生成。
- 2026-11-28 opencv-no-c 的 `warp_perspective` 处理一张图 339ms、`cvt_color` 转 Lab 23ms（480 像素图）、全尺寸 `dilate` 约 70ms → 都是逐像素参考实现 → 自写采样循环 / 手算 YCrCb / 缩小后再 dilate，见 `code-checklist.md` 第 5 条。
- 2026-11-28 同一张 w2 照片，PIL 解码和 zune-jpeg 解码的像素有细微差别，曾让找边在两种解码下结果不同 → 找边参数要在两种解码下都验证（scratch harness 用 PIL，`cargo test` 用 zune）。
- 2026-11-28 VisionKit 在开发者工具里不可用，e2e 只显示 `ocr: unsupported`；图片里没有文字时 VisionKit 不发任何事件，只能靠超时判断（`utils/ocr.js` 的 `OCR_TIMEOUT`）。
- 2026-11-28 w2 真机识别一直超时 → 传给 `runOCR` 的是全尺寸页面（长边约 2000 像素），VisionKit 不回应 → 先缩到长边 1280（超时再试 960）后真机识别正常（`index.js` 的 `OCR_SIDES`）。具体尺寸上限官方文档没查到。
- 2026-11-28 git-commit 检查脚本会用默认 prettier 把 `index.js` 整文件改成双引号加分号 → 仓库无 prettier 配置，丢弃这类改动，保持单引号无分号。
