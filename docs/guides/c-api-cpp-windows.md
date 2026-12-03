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

## 3. `PreparedRunner` 的 seed 格式

`PreparedRunner` 只预解析队伍；每局的 seed 由创建 Runner 时的参数传入，原始文本中的 seed 不会保存在 prepared 句柄里。

### 3.1 错误写法

不要把 seed 当作裸值传入（例如 `33554431@!`）。裸值不是完整的 seed 行，无法保证与 raw 文本中 `seed:...` 的输入语义一致；对照两条路径时应统一使用完整格式。

### 3.2 正确写法

调用 `tswn_runner_new_from_prepared()` 时，不传 seed 就传 `NULL`，传 seed 则必须传入**完整 seed 行**：

```text
seed:33554431@!
```

### 3.3 为什么必须这样

`raw` 路径本质上是在原始输入文本里追加一整行 `seed:33554431@!`。为了保持与 `raw` 路径完全一致，`prepared` 路径也必须传同样格式的字符串。

## 4. `raw` 无 seed 与 `prepared` 无 seed 是否一致

在相同的队伍和 `eval_rq` 下，raw 文本不含 seed 行与 prepared 创建 Runner 时传 `NULL`，走的是同一条无 seed 初始化路径。[C API 实现](../../crates/tswn_capi/src/runner_api.rs) 会把 raw 拆成队伍和 seed 再调用核心 Runner，而 [核心会话构造](../../crates/tswn_core/src/runtime/session.rs) 的 raw 路径也是先准备队伍，再按 seed 创建对局。有 seed 时，把 raw 文本里的完整 `seed:...` 行传给 `tswn_runner_new_from_prepared()`，就能保持一致的输入语义。

## 5. Windows 下的链接形式

Windows MSVC 打包后，`lib/` 目录下通常包含以下文件（开启调试信息时还可能有 `tswn_capi.pdb`，默认 release 包不保证附带，打包脚本只收集当前构建实际产出的文件）：

- `tswn_capi.dll`：动态库本体
- `tswn_capi.dll.lib`：import lib，供动态链接使用
- `tswn_capi.lib`：staticlib，供静态链接使用
- `tswn_capi.dll.exp`：导出文件

## 6. `clang++` 动态链接命令

这是 Windows 下最稳妥的方案。以下命令仍以 C API 包根目录 `crates/tswn_capi/dist/capi` 为工作目录。

### 6.1 编译 `raw` 版

```powershell
clang++ openbox_capi.cpp lib/tswn_capi.dll.lib -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 6.2 编译 `prepared` 版

```powershell
clang++ openbox_capi_prepare.cpp lib/tswn_capi.dll.lib -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 6.3 运行前需要 DLL

动态链接后，运行前要确保程序能找到 `tswn_capi.dll`。最简单的做法是把 DLL 复制到当前目录：

```powershell
copy lib\tswn_capi.dll .
.\openbox_capi.exe
.\openbox_capi_prepare.exe
```

## 7. `clang++` 静态链接命令

如果希望把 `tswn_capi` 直接静态链接进可执行文件，可以改用 `tswn_capi.lib`。不过在 Windows 下静态链接通常还需要补充系统库，目前已验证的一种情况是需要加上 `ntdll.lib`。

Developer PowerShell 已经配置好了 Windows SDK 库搜索路径，因此命令行直接写 `ntdll.lib` 即可；如果在其他环境下编译，请传入本机对应 SDK 版本和目标架构下的 `ntdll.lib` 完整路径，其余系统库按具体链接报错补充。

### 7.1 编译 `raw` 版

```powershell
clang++ openbox_capi.cpp lib/tswn_capi.lib ntdll.lib -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 7.2 编译 `prepared` 版

```powershell
clang++ openbox_capi_prepare.cpp lib/tswn_capi.lib ntdll.lib -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 7.3 静态链接时的现象

如果漏掉 `ntdll.lib`，通常会遇到类似下面的链接错误，补上 `ntdll.lib` 即可解决：

```text
unresolved external symbol __imp_NtWriteFile
unresolved external symbol __imp_RtlNtStatusToDosError
fatal error LNK1120
```

## 8. `g++` / MinGW 动态链接

### 8.1 可尝试命令

```powershell
g++ openbox_capi.cpp lib/tswn_capi.dll.lib -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
```

```powershell
g++ openbox_capi_prepare.cpp lib/tswn_capi.dll.lib -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```

### 8.2 但需要注意

`tswn_capi.dll.lib` 通常是 **MSVC 风格 import lib**，`g++` / MinGW 未必能识别这种格式。如果遇到 `file format not recognized`、`undefined reference` 或提示无法使用 `.dll.lib`，并不是命令写错了，而是 `g++` 不兼容该格式。

## 9. `g++` 更稳的做法：先生成 `.dll.a`

如果用 MinGW / `g++` 做动态链接，建议先从 DLL 生成 MinGW 风格的 import lib（`libtswn_capi.dll.a`），再链接（运行时依然需要 `tswn_capi.dll`）：

### 9.1 从 DLL 生成 `.def`

```powershell
gendef lib\tswn_capi.dll
```

### 9.2 从 `.def` 生成 `.dll.a`

```powershell
dlltool -d tswn_capi.def -l libtswn_capi.dll.a -D tswn_capi.dll
```

### 9.3 然后再用 `g++`

```powershell
g++ openbox_capi.cpp libtswn_capi.dll.a -o openbox_capi.exe -O3 -ffast-math -funroll-loops -Iinclude
```

```powershell
g++ openbox_capi_prepare.cpp libtswn_capi.dll.a -o openbox_capi_prepare.exe -O3 -ffast-math -funroll-loops -Iinclude
```

## 10. 推荐顺序

在 Windows 下推荐按以下优先级选择链接方式：

### 推荐 1：`clang++` 动态链接

命令最简单，不需要额外补系统库，也直接兼容打包产物里的 `tswn_capi.dll.lib`。

### 推荐 2：`clang++` 静态链接

优点是生成的 exe 不依赖 `tswn_capi.dll`；缺点是需要额外链接 `ntdll.lib`，也更容易遇到其他系统库依赖问题。

### 推荐 3：`g++`

仅在明确使用 MinGW / `g++` 工具链时考虑；若不能直接使用 `.dll.lib`，需按第 9 节先转成 `.dll.a`。

## 11. 运行时输入

自备程序如果从文件读取输入，可以约定读取当前目录下的 `input.txt`，例如：

```text
喘际瞬爆@昀澤
蕾蒂·怀特洛可-65HEZHB264LFPFQ@Squall
```

如果程序还从标准输入读取测试次数，可以输入如 `10000`。这些输入约定完全由调用程序自行决定；仓库自带的 C 示例直接内置了输入，不需要额外准备 `input.txt` 或测试次数。

## 12. 常见报错与排查

### 12.1 找不到头文件

报 `fatal error: 'tswn_capi.h' file not found` 时，检查源码是否写了 `#include "tswn_capi.h"`，以及编译命令是否传入了 `-Iinclude`。

### 12.2 动态运行时找不到 DLL

报找不到 `tswn_capi.dll` 时，把 `tswn_capi.dll` 复制到 exe 同目录，或者把 DLL 所在目录加入 `PATH`。

### 12.3 静态链接缺少 `NtWriteFile` / `RtlNtStatusToDosError`

在链接命令中补充 `ntdll.lib`（非 Developer PowerShell 环境需传完整路径）。

### 12.4 `g++` 无法识别 `.dll.lib`

这是库格式不兼容导致的，不是命令语法有误。可以改用 `clang++`，或者按第 9 节把 DLL 转换成 `.dll.a` 后再链接。

## 13. 备注

长期维护自己的 C++ 调用程序时，建议保持几条简单约定：头文件统一写 `#include "tswn_capi.h"`，不在源码里硬编码 `#pragma comment(lib, ...)`，`PreparedRunner` 的 seed 永远传完整 `seed:...` 行；Windows 下的默认编译方式优先使用 `clang++` 动态链接。
