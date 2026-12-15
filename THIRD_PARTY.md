# 来源与许可证

本项目非官方工具。

## AARC

- 上游为 [AARC](https://gitee.com/au114514/aarc)，版权归 AARC 团队及贡献者。
- 此适配器实现参阅了 `5992f35..6154df1b` 的存档字段。当时参阅的上游版本继续适用 [Apache-2.0](LICENSE-APACHE-2.0)。[当前上游许可证](https://gitee.com/au114514/aarc/blob/master/LICENSE) 为 AGPL-3.0，详见 [AARC 许可证变更公告](https://aarc.jowei19.com/#/agpl-notice)。
- 新版兼容性核对使用 [`66cbaee`](https://gitee.com/au114514/aarc/commit/66cbaeea85b7993f1262f2f552e465539faabf6f) 的存档模型与绘制行为。适配代码在 `src/aarc/` 独立实现，采用 [AGPL-3.0-only](LICENSE-AGPL-3.0)。AARC 存档里的样式脚本与图片资源可各自带有版权及许可声明。

## Rail Map Painter

- 上游：[railmapgen/rmp](https://github.com/railmapgen/rmp)，GPL-3.0-only，权利归原作者及贡献者所有。
- 参考文件：`src/util/to-rmg.ts`、`src/components/svgs/stations/`、线路样式及标识组件。

## 依赖与用户资源

构建时按 `Cargo.lock` 生成 [依赖许可及通知](THIRD_PARTY_LICENSES.txt)，保留在仓库中。

转换输出中的第三方图形、字体和标识仍受各自许可约束。

## Railability Store

Web 端在转换 RMP 文件时按需从 `https://railab.cc/store/packages/` 加载命中的样式包（不随源码、WASM 或 `dist/` 复制打包）。各交通系统的图形标识归相应权利人所有。

## x2railx-aarcs-vm

组件参考 AARC 的车站样式协议，源代码位于 packages/x2railx-aarcs-vm，按 AGPL-3.0-only 发布。运行时使用 QuickJS、quickjs-emscripten 和 Acorn。相关许可随构建产物的 NOTICE.txt 分发。用户导入的第三方样式及其图形保留各自权利归属。
