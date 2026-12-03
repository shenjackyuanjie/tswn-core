# Runtime 分配计数探针

这是一个独立的小型 Cargo workspace，不会给主生产 workspace 增加依赖。探针包装了同版本的 `mimalloc::MiMalloc`，构建时为 `tswn_core` 关闭默认 allocator feature 并保留 `no_debug,png_render`，release 配置使用 fat LTO 和单 codegen unit。

```sh
cargo build --locked --release --manifest-path tools/perf-allocation-probe/Cargo.toml
tools/perf-allocation-probe/target/release/allocation-probe --input INPUT85 --start 0 --runs 1000 --threads 1
tools/perf-allocation-probe/target/release/allocation-probe --input STABLE32 --start 2000000 --runs 1000 --threads 1
```

Windows 下的可执行文件带有 `.exe` 后缀；如果设置了 `CARGO_TARGET_DIR`，需要相应调整二进制路径。做跨版本对比时，除了要比较的 core 路径外，其余源码、锁文件、编译器、编译参数、输入、起始 seed 与线程数应保持一致。

输入解析遵循与 `perf_runtime` 相同的规则：支持单个文件或非递归按文件名排序的 `.txt` 目录，通过公开解析器分组，丢弃文本附带的 seed，改用 batch 原始轮次 seed。`start=0` 时直接调用完整的公开胜率 API；`start` 非零时限定单线程执行，并在计数窗口内依次完成 prepared 构造、区间 API 调用与释放。统计范围包含准备、模拟与内部释放阶段，不包含文件读取解析与 JSON 输出。

输出的 JSONL 记录包含 alloc/zeroed/realloc/dealloc 次数、成功请求和释放的字节数、当前及峰值的请求 live 字节数，同时保留 total/wins/errors/guard 摘要字段。对比分配数据前必须先确认行为摘要完全一致；若 guard 非零需如实保留。

限制：

- 不适合用来测延迟或吞吐，因为原子计数本身会干扰执行耗时。
- `alloc_calls` 包含 `alloc_zeroed`，`realloc_calls` 单独统计；只有成功的分配请求才累加字节数，失败的 `realloc` 会保留原 live 值。
- `realloc` 按完整的新请求字节数统计，而非实际复制量，也观测不到分配器内部的短暂双缓冲峰值。
- 统计到的请求 live/peak 并不等同于进程 RSS，不包含 mimalloc 保留页、内部元数据或绕过全局分配器的 C 层分配。
- 多线程下的快照不具备事务一致性，建议优先使用单线程；`peak_extra` 仅表示相对窗口初始 live 的增量，并非严格的所有权统计。
- 窗口内净 live 归零仅说明该区间内分配与释放配平，不能作为通用的无内存泄漏证明。
- 输出的原始 `input` 字段可能带有本机路径，对外发布报告时应只保留文件名和派生指标，不要直接上传原始日志或主机信息。
