# 通用条目（跨语言）

## 1. 真实 AppID 不入库

`miniprogram/project.config.json` 的 `appid` 必须是 `touristappid`；真实 AppID 只写在已被 git 忽略的 `miniprogram/project.private.config.json`。开发者工具打开工程时可能把 AppID 写回 `project.config.json`，提交前检查。

- 反例：提交后 `project.config.json` 里出现 `"appid": "wx..."`。
- 正例：`grep '"appid"' miniprogram/project.config.json` 输出 `touristappid`。
- 强制：无（靠自检）

## 2. wasm 必须是 WebAssembly MVP

iOS 的 `WXWebAssembly` 只认 MVP。只用 `./build.sh` 构建（`-C target-cpu=mvp` + wx-wasm-bindgen 调 `wasm-opt` 降级）；`crate/Cargo.toml` 的 `wasm-bindgen` 版本必须和 wx-wasm-bindgen 一致（当前 `=0.2.130`）。

- 反例：直接 `cargo build --target wasm32-unknown-unknown` 后拷产物，或升级 wasm-bindgen 版本。
- 正例：`./build.sh` 的输出里有 `lowered ... to the WebAssembly MVP`，`grep -c externref miniprogram/pkg/paper_flat.js` 为 0。
- 强制：无（靠自检）

## 3. wasm 导出函数与小程序调用要一起改

`crate/src/lib.rs` 里 `#[wasm_bindgen]` 函数的参数、返回格式（如 `detect_page` 返回 16 个数、空数组表示失败）是 `miniprogram/pages/index/index.js` 依赖的契约。改了一边必须同步改另一边，并跑 e2e。

- 强制：`cd test && npm run devtools`

## 4. 不为小功能引入大依赖

wasm 体积直接计入小程序包（主包上限 2MB）。新增 Rust 依赖前确认 opencv-no-c 或现有代码里没有同类能力，并对比 `miniprogram/pkg/paper_flat_bg.wasm` 前后大小。

## 5. 注意 opencv-no-c 里慢的函数

opencv-no-c 部分函数是逐像素参考实现，比手写慢约十倍：`warp_perspective`、`INTER_AREA` 的 `resize`、`cvt_color` 转 Lab / YCrCb、大核 `dilate`、5×5 的 `morphologyEx` 和 `GaussianBlur`。在全尺寸图上调用前先在 bench 里量；已有替代做法：自写采样循环、`Interpolation::Linear`、手算色差通道、在缩小图上 `dilate`、`image.rs` 的 `close5` / `gaussian5`（`tests.rs` 的 `hand_written_filters_match_opencv` 保证和 OpenCV 逐位一致）。

---

# 语言专项（按语言拆分）

改了哪种语言的代码，就逐条对照对应文件。新增 / 删除语言文件后重跑 `reindex.py` 刷新下面的列表。

<!-- CHECKLIST:START -->
- [代码 checklist：JavaScript 专项](code-checklist/javascript.md) — 改 JavaScript 代码（小程序 `miniprogram/`、e2e 脚本 `test/`）时必须逐条对照的语言专项；通用条目见上级的 `code-checklist.md`。
- [代码 checklist：Rust 专项](code-checklist/rust.md) — 改 Rust 代码时必须逐条对照的语言专项；通用条目见上级的 `code-checklist.md`。
<!-- CHECKLIST:END -->
