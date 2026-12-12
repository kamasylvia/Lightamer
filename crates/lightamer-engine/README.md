# lightamer-engine

命令引擎：一切前端的唯一入口，原子分发加作业池加事件。

- 层：L4（见 `crates/README.md` 总表 `lightamer-engine` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`Engine::execute`（唯一写入口；失败是类型化 `CommandError`，读走快照，通知走 `Event`）。B14-2b：`develop.set`/`develop.updateInteraction` 的 `blend` 对象带可选 `mode`（线上名经 `BlendMode` 的 serde；缺席保留、显式 `normal2` 复位、`null` 模式蒙版一起清）。
- 单独跑测试：`cargo test -p lightamer-engine`。
