# 开发环境 / 推送 / 发布

> 本机工具、AppID 存放、推送账号、预览与上传小程序的步骤。

## 开发环境

- Rust：`rustup target add wasm32-unknown-unknown`；`brew install binaryen`（`wasm-opt`）；`cargo install --git https://github.com/BenLocal/wx-wasm-bindgen`。
- 小程序依赖：在 `miniprogram/` 里 `npm install`（TDesign 由 `postinstall` 复制到 `miniprogram_npm/`）。
- 微信开发者工具 CLI：`/Applications/wechatwebdevtools.app/Contents/MacOS/cli`（其他位置用 `WECHAT_DEVTOOLS_CLI` 指定）；需登录并在 设置 → 安全设置 打开「服务端口」。

## AppID

- 正式 AppID 只放 `miniprogram/project.private.config.json`（已被 git 忽略）；`project.config.json` 保持 `touristappid`。
- 账号主体是个人，不能认证。

## Git 推送

- 远端 `https://BenLocal@github.com/BenLocal/paper-flat.git`，用 BenLocal 账号推送，仓库里已配好本地 credential helper。
- 只在用户要求时 push。

## 预览 / 发布

```bash
./build.sh
CLI=/Applications/wechatwebdevtools.app/Contents/MacOS/cli
# 预览二维码（同时看包大小）
$CLI preview --project "$PWD/miniprogram" --qr-format image --qr-output /path/preview.png
# 上传版本，之后在 mp.weixin.qq.com 提交审核
$CLI upload --project "$PWD/miniprogram" -v 1.0.1 -d "说明"
```
