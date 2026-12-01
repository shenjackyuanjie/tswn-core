#!/usr/bin/env python3
"""按 PGO（profile-guided optimization）流程构建 tswn 二进制。

三步走：

1. `-Cprofile-generate` 构建带插桩的二进制；
2. 用固定训练输入跑一遍，产出 `.profraw`；
3. `llvm-profdata merge` 后用 `-Cprofile-use` 重新构建。

CLI 训练输入默认使用 `docs/perf/fixed_cases_30`（覆盖 1v1 / 2v2 / ffa / 3v3v3）
加一份评分输入，全部单线程执行：LLVM 的 IR 插桩计数器不是原子的，多线程训练
会丢计数。

win-rate 以八个 worker 训练普通 1v1 与 2v2，生成同一份 tswn-cli。
插桩构建使用原子计数，最终构建只读取合并后的 profile。

Openbox 的训练靶子仍指向迁移前的资源目录，当前不能直接用于完整发布；
普通发布使用 `build_all.py --release`。现行约束见 `docs/perf/guides/performance.md`。
PGO 收益取决于提交、训练集和机器，需用相同构建口径进行同机交替比较。

用法示例：

```powershell
python scripts/pgo_build.py
python scripts/pgo_build.py --train-runs 8000 --out-dir target/pgo
python scripts/pgo_build.py --kind win-rate
```
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT_DIR = ROOT / "target" / "pgo"
DEFAULT_TRAIN_DIR = ROOT / "docs" / "perf" / "fixed_cases_30"
SCORE_TRAIN_INPUT = ROOT / "docs" / "perf" / "pgo_training" / "score.txt"
CQP_PLAYERS = ROOT / "docs" / "perf" / "cqp" / "sqp6000_first20.txt"
CQP_TARGET_DIR = ROOT / "crates" / "tswn_openbox" / "assets" / "targets"


class PgoError(RuntimeError):
    """PGO 流程中的可预期失败。"""


def run(command: list[str], *, env: dict[str, str] | None = None, cwd: Path = ROOT, quiet: bool = False) -> None:
    printable = " ".join(command)
    print(f"[pgo] $ {printable}", flush=True)
    result = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        stdout=subprocess.DEVNULL if quiet else None,
        stderr=None,
    )
    if result.returncode != 0:
        raise PgoError(f"命令失败（exit {result.returncode}）：{printable}")


def rustc_llvm_major() -> int:
    output = subprocess.run(["rustc", "-vV"], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    match = re.search(r"^LLVM version: (\d+)", output, re.MULTILINE)
    if match is None:
        raise PgoError("无法从 rustc -vV 读取 LLVM 版本")
    return int(match.group(1))


def profdata_llvm_major(profdata: str) -> int:
    output = subprocess.run([profdata, "--version"], capture_output=True, text=True, check=True).stdout
    match = re.search(r"LLVM version (\d+)", output)
    if match is None:
        raise PgoError(f"无法从 {profdata} --version 读取 LLVM 版本")
    return int(match.group(1))


def resolve_profdata(explicit: str | None) -> str:
    candidates: list[str] = []
    if explicit:
        candidates.append(explicit)
    else:
        found = shutil.which("llvm-profdata")
        if found:
            candidates.append(found)
        # rustup component add llvm-tools-preview 装出来的版本一定和 rustc 对齐。
        sysroot = subprocess.run(
            ["rustc", "--print", "sysroot"], cwd=ROOT, capture_output=True, text=True, check=True
        ).stdout.strip()
        for host_bin in (Path(sysroot) / "lib" / "rustlib").glob("*/bin"):
            for name in ("llvm-profdata.exe", "llvm-profdata"):
                candidate = host_bin / name
                if candidate.exists():
                    candidates.append(str(candidate))
    if not candidates:
        raise PgoError(
            "找不到 llvm-profdata。安装方式二选一：\n"
            "  rustup component add llvm-tools-preview\n"
            "  或安装与 rustc 同 LLVM 大版本的独立 LLVM，并用 --llvm-profdata 指定路径"
        )

    wanted = rustc_llvm_major()
    mismatched: list[str] = []
    for candidate in candidates:
        try:
            major = profdata_llvm_major(candidate)
        except (subprocess.CalledProcessError, OSError, PgoError):
            continue
        if major == wanted:
            print(f"[pgo] llvm-profdata: {candidate} (LLVM {major})")
            return candidate
        mismatched.append(f"{candidate} (LLVM {major})")

    detail = "；".join(mismatched) if mismatched else "无可用候选"
    raise PgoError(f"llvm-profdata 的 LLVM 大版本必须等于 rustc 的 LLVM {wanted}，当前：{detail}")


def cargo_env(extra_rustflags: list[str], keep_wrapper: bool) -> dict[str, str]:
    env = dict(os.environ)
    # 与 Cargo 使用相同的优先级，并让含空格的 profile 路径保持为一个参数。
    existing = env.pop("RUSTFLAGS", "").split()
    encoded = env.get("CARGO_ENCODED_RUSTFLAGS")
    if encoded is not None:
        existing = encoded.split("\x1f") if encoded else []
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([*existing, *extra_rustflags])
    if not keep_wrapper:
        # profile-generate 的产物不可缓存，且 wrapper 在 RUSTFLAGS 变化时容易超时。
        env.pop("RUSTC_WRAPPER", None)
        env.pop("RUSTC_WORKSPACE_WRAPPER", None)
    return env


def cargo_build(
    package: str, binary: str | None, features: str, target_dir: Path, env: dict[str, str], *, target: str | None = None
) -> None:
    command = ["cargo", "build", "--release", "-p", package, "--target-dir", str(target_dir)]
    if target is not None:
        command += ["--target", target]
    if binary:
        command += ["--bin", binary]
    if features:
        command += ["--features", features]
    run(command, env=env)


def train_inputs(train_dir: Path) -> list[Path]:
    inputs = sorted(train_dir.glob("*.txt"))
    if not inputs:
        raise PgoError(f"训练输入目录为空：{train_dir}")
    return inputs


def run_cli_training(binary: Path, inputs: list[Path], runs: int, score_input: Path | None) -> None:
    print(f"[pgo] 训练：{len(inputs)} 个胜率输入 x {runs} 场（单线程）", flush=True)
    for path in inputs:
        run(
            [str(binary), "bench", "auto", "-f", str(path), "-n", str(runs), "-s"],
            quiet=True,
        )
    if score_input is not None and score_input.exists():
        print("[pgo] 训练：评分路径", flush=True)
        run([str(binary), "bench", "auto", "-f", str(score_input), "-n", str(runs), "-s"], quiet=True)


def run_win_rate_training(binary: Path, runs: int, train_dir: Path | None, raw_dir: Path) -> None:
    """用胜率命令本身训练八线程路径。内置阵容独立于 fixed30 验收输入。"""
    if train_dir is None:
        inputs = []
        for size in (1, 2):
            for matchup in range(8):
                teams = [
                    "+".join(f"pgo-{clan}-{size}-{matchup}-{seat}@{clan}" for seat in range(size))
                    for clan in ("red", "blue")
                ]
                inputs.append(("-r", "\n".join(teams)))
    else:
        inputs = [("-f", str(path)) for path in train_inputs(train_dir.resolve())]
    env = dict(os.environ, LLVM_PROFILE_FILE=str(raw_dir / "win-rate-%m-%p.profraw"))
    print(f"[pgo] 训练：{len(inputs)} 个胜率输入 × {runs} 场，固定 8 线程", flush=True)
    for flag, value in inputs:
        command = [str(binary), "bench", "win-rate", flag, value, "-n", str(runs), "-t", "8"]
        result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True)
        # CLI 会把部分输入错误写到 stderr 后正常退出，必须同时核对实际完成局数。
        output = result.stdout.decode("utf-8", errors="replace")
        summary = re.search(r"^胜率: [\d.]+%\s+\((\d+)/(\d+)\)\s*$", output, re.M)
        if result.returncode or summary is None or int(summary[2]) != runs or int(summary[1]) > runs:
            detail = (result.stderr or result.stdout).decode("utf-8", errors="replace").strip()
            raise PgoError(f"胜率训练未完成 {runs} 场（{value}）：{detail}")


def run_openbox_training(binary: Path, runs: int) -> None:
    """用 openbox_mem_probe 跑 CQP 批量胜率作为 openbox 的训练负载。

    GUI 与探针链接同一份 tswn_core 热路径，因此探针采到的 profile 对 GUI 同样有效；
    探针是无界面可脚本化的入口，适合做训练驱动。
    """
    targets = sorted(CQP_TARGET_DIR.glob("*.txt"))
    if not targets or not CQP_PLAYERS.exists():
        raise PgoError(f"openbox 训练输入缺失：{CQP_PLAYERS} / {CQP_TARGET_DIR}")
    print(f"[pgo] 训练：{len(targets)} 份靶子 x {runs} 场（单线程 CQP）", flush=True)
    for target in targets:
        run(
            [
                str(binary),
                "--players",
                str(CQP_PLAYERS),
                "--targets",
                str(target),
                "--limit",
                "all",
                "--target-limit",
                "all",
                "--count",
                str(runs),
                "--threads",
                "1",
                "--report-ms",
                "600000",
            ],
            quiet=True,
        )


def merge_profiles(profdata: str, raw_dir: Path, out_file: Path) -> None:
    raws = list(raw_dir.glob("*.profraw"))
    if not raws:
        raise PgoError(f"训练没有产出 .profraw：{raw_dir}")
    print(f"[pgo] 合并 {len(raws)} 份 profraw -> {out_file}", flush=True)
    run([profdata, "merge", "-o", str(out_file), str(raw_dir)])


def train_win_rate_profile(binary: Path, runs: int, train_dir: Path | None, profdata: str, out_dir: Path) -> Path:
    # 每次只合并本次训练产生的计数。内容散列进入 rustc 参数，使 Cargo 在重新训练后识别 profile 变化。
    with tempfile.TemporaryDirectory(dir=out_dir, prefix="training-") as directory:
        stage = Path(directory)
        raw_dir = stage / "raw"
        raw_dir.mkdir()
        run_win_rate_training(binary, runs, train_dir, raw_dir)
        merged = stage / "merged.profdata"
        merge_profiles(profdata, raw_dir, merged)
        checksum = hashlib.sha256(merged.read_bytes()).hexdigest()
        profile = out_dir / f"{checksum}.profdata"
        if not profile.exists():
            merged.replace(profile)
        current = stage / "current-profile"
        current.write_text(checksum, encoding="ascii")
        current.replace(out_dir / "current-profile")
        return profile


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="PGO 构建 tswn 二进制")
    parser.add_argument(
        "--kind",
        choices=("cli", "win-rate", "openbox"),
        default="cli",
        help="训练负载类型：cli 跑固定 case 和评分，win-rate 训练普通双队八线程胜率，openbox 使用 CQP 探针（默认 cli）",
    )
    parser.add_argument(
        "--features",
        default=None,
        help="Cargo features 以逗号分隔。cli 默认 no_debug，win-rate 和 openbox 默认 no_debug,mimalloc_alloc",
    )
    parser.add_argument("--out-dir", default=str(DEFAULT_OUT_DIR), help=f"PGO 工作目录（默认 {DEFAULT_OUT_DIR}）")
    parser.add_argument("--train-dir", type=Path, help="自选训练输入目录。win-rate 每行一队、队员以 + 分隔，默认使用内置普通双队阵容")
    parser.add_argument(
        "--train-runs",
        type=int,
        default=None,
        help="每个训练输入的场数。win-rate 默认 8000，cli 默认 5000，openbox 默认 1500",
    )
    parser.add_argument("--llvm-profdata", default=None, help="llvm-profdata 路径；默认自动查找")
    parser.add_argument("--skip-train", action="store_true", help="复用已有 profdata，只做 profile-use 构建")
    parser.add_argument("--keep-rustc-wrapper", action="store_true", help="保留 RUSTC_WRAPPER（默认在 PGO 构建中清掉）")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.kind in ("cli", "win-rate"):
        package, instrumented_bin, final_bin = "tswn_core", "tswn-cli", "tswn-cli"
        default_features = "no_debug,mimalloc_alloc" if args.kind == "win-rate" else "no_debug"
        features = default_features if args.features is None else args.features
        default_runs = 8000 if args.kind == "win-rate" else 5000
        train_runs = default_runs if args.train_runs is None else args.train_runs
    else:
        # openbox 的最终产物是 GUI，但训练要用可脚本化的探针；两者共享同一份 tswn_core 热路径。
        package, instrumented_bin, final_bin = "tswn_openbox", "openbox_mem_probe", None
        features = "no_debug,mimalloc_alloc" if args.features is None else args.features
        train_runs = 1500 if args.train_runs is None else args.train_runs

    out_dir = Path(args.out_dir)
    if not out_dir.is_absolute():
        out_dir = ROOT / out_dir
    out_dir = out_dir / args.kind
    raw_dir = out_dir / "profraw"
    profdata_file = out_dir / "merged.profdata"
    gen_target = out_dir / "build-generate"
    use_target = out_dir / "build-use"
    try:
        # 单独指定本机 target，只给目标代码插桩。
        target = None
        if args.kind == "win-rate":
            target = subprocess.check_output(["rustc", "--print", "host-tuple"], cwd=ROOT, text=True).strip()
        release_dir = Path(target or "") / "release"
        if not args.skip_train:
            if train_runs <= 0:
                raise PgoError("--train-runs 必须为正数")
            profdata = resolve_profdata(args.llvm_profdata)
            if args.kind == "win-rate":
                if train_runs < 100:
                    raise PgoError("固定八线程训练每组至少需要 100 场，更小的批次会由 Runtime 串行执行")
                generate_flags = ["-Cprofile-generate", "-Cllvm-args=-instrprof-atomic-counter-update-all"]
            else:
                if raw_dir.exists():
                    shutil.rmtree(raw_dir)
                raw_dir.mkdir(parents=True, exist_ok=True)
                generate_flags = [f"-Cprofile-generate={raw_dir}"]
            gen_env = cargo_env(generate_flags, args.keep_rustc_wrapper)
            cargo_build(package, instrumented_bin, features, gen_target, gen_env, target=target)

            suffix = ".exe" if os.name == "nt" else ""
            instrumented = gen_target / release_dir / (instrumented_bin + suffix)
            if not instrumented.exists():
                raise PgoError(f"插桩二进制不存在：{instrumented}")
            if args.kind == "win-rate":
                profdata_file = train_win_rate_profile(instrumented, train_runs, args.train_dir, profdata, out_dir)
            else:
                if args.kind == "cli":
                    score_input = SCORE_TRAIN_INPUT if SCORE_TRAIN_INPUT.exists() else None
                    run_cli_training(instrumented, train_inputs(args.train_dir or DEFAULT_TRAIN_DIR), train_runs, score_input)
                else:
                    run_openbox_training(instrumented, train_runs)
                merge_profiles(profdata, raw_dir, profdata_file)
        elif args.kind == "win-rate":
            current = out_dir / "current-profile"
            if not current.is_file():
                raise PgoError(f"--skip-train 需要先完成一次胜率训练：{out_dir}")
            checksum = current.read_text(encoding="ascii").strip()
            if not re.fullmatch("[0-9a-f]{64}", checksum):
                raise PgoError(f"无效的胜率 profile 记录：{current}")
            profdata_file = out_dir / f"{checksum}.profdata"
        if not profdata_file.is_file():
            raise PgoError(f"--skip-train 需要已存在的 profdata：{profdata_file}")

        use_env = cargo_env([f"-Cprofile-use={profdata_file}"], args.keep_rustc_wrapper)
        cargo_build(package, final_bin, features, use_target, use_env, target=target)
    except (PgoError, OSError, subprocess.CalledProcessError) as error:
        print(f"[pgo] 失败：{error}", file=sys.stderr)
        return 1

    print()
    print(f"[pgo] profdata : {profdata_file}")
    print(f"[pgo] 产物目录 : {use_target / release_dir}")
    print("[pgo] 提醒：正式留档请记录被测 commit 与 profdata 的生成参数，不同 profile 的结果不可直接比较。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
