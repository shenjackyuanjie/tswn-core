# 项目历史与兼容复盘

[返回文档中心](../README.md)

这个目录保留项目背景、原始实现研究和历史排查结论。阅读这些材料时需要注意各篇标注的源码基线；现行 Rust 架构见 [core 原理指南](../core-guide/README.md)，调用方式见 [公共 API](../reference/public-api.md)。

## 项目背景

- [项目起源](project-origins.md)：从逆向 Dart 网页实现到 Rust 重写的背景随笔。
- [旧项目 README](legacy-readme.md)：原 `README.old.md`，保留作者的早期介绍与开发随笔。

## 原始实现与历史方案

- [原始 Dart 架构](dart-architecture.md)：Dart 模块与调用时序，供原始行为研究使用。
- [why_ns 机制与排查复盘](why-ns-review.md)：合并原四篇分析，说明 JS 构造序号、门控与已定位的兼容差异。
- [Runtime 架构评估（2026-10-14 未实施提案）](runtime-redesign-assessment.md)：基于 `6dd89dc7` 的执行内核静态重构提案，尚未实施，仅作设计参考。

## 查阅完整历史

已完成的 `0.5.0` 之前 `tswn_case_miner` 号库回归方案（2026-04-22 曾跑出 `sqp6000` 15,792 局 0 差异、`sqp5900` 24,000 局 3 差异；工具已于 `0.5.0` 删除）、Runtime/custom 迁移、旧 Storage 方案和旧工作区约定，可从 [整理前的 Git 快照](https://github.com/shenjackyuanjie/tswn-core/tree/821e3d47439983099e256bc2a07898a8b999bef8/docs/archive) 及后续 Git 历史查阅。现行 release 与冻结 corpus 检查入口为 `python scripts/check_runtime_release.py --corpus`，升级替代关系继续维护在 [Runtime 迁移指南](../guides/runtime-0.5-migration.md)，开发约定维护在 [AGENTS.md](../../AGENTS.md)。

版本和实验的原始证据分别保存在 [版本记录](../releases/README.md)、[性能资料](../perf/README.md) 和 [差分报告](../diff/README.md)。
