# PTDS Rust · 当前研发入口

本分支保留迁移基线 `c6b0daab3d538f6722a761429e2d164445282aaf` 的源码和治理原件。日常研发使用同一受管仓库的唯一候选分支 `candidate/0.3.0-preview.1`。进入产品研发或 Mac 平台执行前，先在该分支核对准确 commit/tree 和在途写集。[现行源码](https://github.com/osszhaoke/PTDS-Rust/tree/candidate/0.3.0-preview.1) · [产品 README](https://github.com/osszhaoke/PTDS-Rust/blob/candidate/0.3.0-preview.1/README.md)

| 要做的事 | 入口 |
| --- | --- |
| 核角色、约束和这次云端接任的范围 | [共同入口](https://github.com/osszhaoke/PTDS-Rust/blob/candidate/0.3.0-preview.1/AGENTS.md) · [Owner 增补原文](https://github.com/osszhaoke/PTDS-Rust/blob/45223c46fa20f741ce7f6f9c923289ceade73f7c/docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md) |
| 查当前能力、调用、授权存储及本地保留 | [受管架构](https://github.com/osszhaoke/PTDS-Rust/blob/candidate/0.3.0-preview.1/docs/handoff/CW01-STOCK-ARCHITECTURE.md) |
| 取必要输入、冷建、恢复或交 Mac 验证 | [现行 Linux Store 与前端组件冷建配方](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/README.md) · [原 A 包：核心 CLI 与 Web 静态资源](https://github.com/osszhaoke/PTDS-Rust/blob/764da72567740a7e0785f6f32760a34ebf4ed9f8/cloud-authority/2026-12-06/current-inputs/README.md) · [受管输入与恢复](https://github.com/osszhaoke/PTDS-Rust/blob/candidate/0.3.0-preview.1/docs/handoff/cloud-recovery.md) · [固定工程验证](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/index.json) |
| 查存量工程线上覆盖、版本差量和复现边界 | [三账综合视图（候选）](https://github.com/osszhaoke/PTDS-Rust/blob/6e88afa48949e0b369a27af576cb6cecd1fb2958/cloud-authority/2026-12-05/assets-repro.md) |

12 月 5 日受管入口的可复核版本为 `45223c46fa20f741ce7f6f9c923289ceade73f7c`，其工程基线提交 `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68` 已整合普通 Mac 构建的 30017 种子入口并通过云端核心验证。既有已签 Build 30017 的包内来源为 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。[固定研发入口](https://github.com/osszhaoke/PTDS-Rust/blob/45223c46fa20f741ce7f6f9c923289ceade73f7c/README.md)
