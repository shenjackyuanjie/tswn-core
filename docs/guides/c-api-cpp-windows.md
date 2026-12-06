# Windows 下使用 `tswn_capi` 编译 C++ 示例

本文介绍在 Windows 环境下链接 `tswn_capi` 的推荐做法，以及 `PreparedRunner` 的 seed 格式与运行目录约定。

适用场景：

- 使用 `clang++` 或 `g++` 编译 C++ 示例
- 动态链接 `tswn_capi.dll.lib` 或静态链接 `tswn_capi.lib`
- 使用 `PreparedRunner`，并核对 `raw` 与 `prepared` 在有/无 seed 下的行为一致性

## 1. 目录与前提

从仓库根目录生成 C API 包，然后进入包根目录：

```powershell
uv run scripts/build_capi.py --release
cd crates/tswn_capi/dist/capi
```

Windows MSVC 构建的目录结构如下；如果使用整合发布包，同样进入其中的 `capi/` 子目录：

```text
capi/
  include/tswn_capi.h
  lib/tswn_capi.dll
  lib/tswn_capi.dll.lib
  lib/tswn_capi.lib
  examples/*.c
```

下文命令均在该包根目录运行。`openbox_capi.cpp`、`openbox_capi_prepare.cpp` 和 `input.txt` 是示例用的自备文件名，不包含在发布包中；运行命令前请先把自己的文件放到包根目录。仓库自带的 C 用例见 [C 示例说明](../../crates/tswn_capi/examples/README.md)、[prepared_runner.c](../../crates/tswn_capi/examples/prepared_runner.c) 和 [runner_fight.c](../../crates/tswn_capi/examples/runner_fight.c)。

请在 Visual Studio Developer PowerShell 中运行 Windows MSVC 链接命令，确认 LLVM 面向 MSVC 目标，并且程序、Rust 库与 Windows SDK 的架构一致。当前 C ABI 版本为 4，头文件和库必须来自同一次构建。`PreparedRunner` 兼容接口依然保留；正式的战斗会话用法可参考 [battle_session.c](../../crates/tswn_capi/examples/battle_session.c)。

## 2. C++ 源文件推荐写法

### 2.1 头文件 include

推荐直接写：

```cpp
#include "tswn_capi.h"
```

然后在编译命令里传入 `-Iinclude`。不建议写相对路径 `#include "capi/include/tswn_capi.h"`，否则会强依赖当前工作目录与目录布局，换个路径就容易找不到头文件。

### 2.2 不要在源码里写 `#pragma comment(lib, ...)`

不建议在源码中写 `#pragma comment(lib, "capi/lib/tswn_capi.lib")`。这样既会和命令行显式传入的库路径重复，一旦工作目录变化，相对路径也很容易失效，导致链接器一边找到了命令行传的库，一边又报错打不开硬编码的相对路径库。推荐把库路径统一放到编译命令里显式传入。

## 3. `PreparedRunner` 的 seed 约定

`tswn_runner_new_from_prepared()` 传入的 seed 须为完整的 `seed:33554431@!` 行（或 `NULL` 表示无 seed），与 `raw` 路径一致，不可仅传裸值；详情见 [C 示例说明](../../crates/tswn_capi/examples/README.md#preparedrunner-的-seed-参数格式)、[C API 实现](../../crates/tswn_capi/src/runner_api.rs) 与 [核心会话构造](../../crates/tswn_core/src/runtime/session.rs)。

## 4. Windows 下的链接形式

Windows MSVC 打包后，`lib/` 目录下通常包含 `tswn_capi.dll`（动态库本体）、`tswn_capi.dll.lib`（import lib）、`tswn_capi.lib`（staticlib）与 `tswn_capi.dll.exp`；开启调试信息时可能附带 `tswn_capi.pdb`。

## 5. 推荐编译与链接命令（包根目录执行）

推荐优先级：**`clang++` 动态链接 > `clang++` 静态链接 > `g++` / MinGW**。

### 5.1 `clang++` 动态链接（首选）

```powershell
clang++ openbox_capi.cpp lib/tswn_capi.dll.lib -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
clang++ openbox_capi_prepare.cpp lib/tswn_capi.dll.lib -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude

# 运行前确保当前目录或 PATH 可找到 tswn_capi.dll
copy lib\tswn_capi.dll .
.\openbox_capi.exe
```

### 5.2 `clang++` 静态链接

静态链接 `tswn_capi.lib` 不依赖运行时 DLL，但在 Windows 上需补充系统库（Developer PowerShell 已配置 SDK 库路径；其他环境请传入 `ntdll.lib` 完整路径，否则会报 `NtWriteFile` / `RtlNtStatusToDosError` 的 `LNK1120`）：

```powershell
clang++ openbox_capi.cpp lib/tswn_capi.lib ntdll.lib -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
clang++ openbox_capi_prepare.cpp lib/tswn_capi.lib ntdll.lib -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 5.3 `g++` / MinGW 动态链接（先生成 `.dll.a`）

`tswn_capi.dll.lib` 为 MSVC 风格 import lib，MinGW / `g++` 若报 `file format not recognized` 或 `undefined reference`，可先从 DLL 导出 `.def` 并生成 `.dll.a` 后再链接（运行时仍需 `tswn_capi.dll`）：

```powershell
gendef lib\tswn_capi.dll
dlltool -d tswn_capi.def -l libtswn_capi.dll.a -D tswn_capi.dll
g++ openbox_capi.cpp libtswn_capi.dll.a -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
g++ openbox_capi_prepare.cpp libtswn_capi.dll.a -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```
