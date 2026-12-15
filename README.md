# x2railx

RMP JSON / AARC JSON / CSL 地图 → RAILX 转换器。选择或拖入文件，在浏览器本地转换并下载。上限 128 MiB；部分外观为近似转换，详见页面转换说明。

在 Railab 网站上转换后可以直接在编辑器中打开。嵌入转换器支持 HTTPS 下的 `*.railab.cc` 与本机 `localhost`、`127.0.0.1` 编辑器。嵌入页面的 `editorOrigin` 参数需要填写编辑器的完整来源，包含协议和非默认端口。

AARC 存档使用 JSON（例如 `地图.aarc.json`）。转换器也可读取保存了存档 JSON 的 `.txt` 文件。RMP 字段映射及转换限制见 [RMP → RAILX](docs/rmp-to-railx.md)。

RMP 转换会根据站点组件和区间主题自动匹配 Website 商店中的样式。已接入北京、成都、广州、杭州、港铁、伦敦、JR 东日本、上海、南京、东京地铁和新加坡 MRT。只把命中的资源写进项目。覆盖范围和限制见 [对象映射](docs/rmp-to-railx.md#41-站点与虚拟节点)。

AARC 自定义车站脚本由 [x2railx-aarcs-vm](docs/aarcs-vm.md) 在转换期间录制，输出可编辑的原生 V2 样式。Web 构建需要 Node.js 22+ 及 npm，普通地图不会加载 VM。

## 构建与部署

Web 端 WASM 不内嵌任何样式包，转换 RMP 时由 Worker 按需从同源 `/store/packages/<city>.rails` 或 `https://railab.cc/store/packages/<city>.rails` 拉取命中的 `.rails` 样式包。

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
sh build.sh
python -m http.server 8080 --directory dist
```

访问 http://localhost:8080 。部署整个 `dist/`，包括许可证、第三方通知。许可证面板提供对应源码下载，仓库入口指向 GitHub。

## 测试

```sh
# 首次测试 AARC 自定义车站样式时构建组件，已运行 sh build.sh 可省略
(cd packages/x2railx-aarcs-vm && npm ci && npm run build)
cargo test --locked
```

## 许可

AARC 导入代码与 `packages/x2railx-aarcs-vm` 采用 [AGPL-3.0-only](LICENSE-AGPL-3.0)，其余本体代码采用 [GPL-3.0-only](LICENSE)。上游版本、依赖许可与署名说明见 [第三方声明](THIRD_PARTY.md)。个人地图放在 `samples/private/`。
