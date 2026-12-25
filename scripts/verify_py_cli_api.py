#!/usr/bin/env python3
"""
验证与 tswn-cli 对齐的 Python API。

默认构建本地 tswn_py 扩展，从 target 内的独立导入目录加载，不安装 wheel：
- 比较胜率摘要与基础胜率 API；
- 校验 score / namer-pf / batch-rate / pair-rate 的组合关系；
- 通过 BattleSession 比较 to_diy 往返后的初始玩家状态；
- 核对图标结构与 PNG/RGBA helper；
- 验证 BattleSession、回放、错误码和类型存根的对应行为。
--skip-build 仅复用现有导入树；源码或依赖变化后先重新构建。
"""

from __future__ import annotations

import argparse
import ast
import importlib
import os
import platform
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
CRATE_DIR = ROOT / "crates" / "tswn_py"
TARGET_DIR = ROOT / "target" / "py_cli_api_verify"
IMPORT_ROOT = TARGET_DIR / "import"
PKG_DIR = IMPORT_ROOT / "tswn_py"


def run(cmd: list[str], cwd: Path = ROOT) -> None:
    print(f"$ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=str(cwd), check=True)


def extension_suffix() -> str:
    return ".pyd" if os.name == "nt" else ".so"


def artifact_suffixes() -> list[str]:
    system = platform.system().lower()
    if system == "windows":
        return [".pyd", ".dll"]
    if system == "darwin":
        return [".dylib", ".so"]
    return [".so"]


def find_artifact(release: bool) -> Path:
    profile = "release" if release else "debug"
    out_dir = ROOT / "target" / profile
    for suffix in artifact_suffixes():
        path = out_dir / f"tswn_py{suffix}"
        if path.exists():
            return path
    for suffix in artifact_suffixes():
        candidates = sorted(out_dir.glob(f"*tswn_py*{suffix}"))
        if candidates:
            return candidates[0]
    raise FileNotFoundError(f"cannot find tswn_py extension artifact in {out_dir}")


def prepare_import_tree(release: bool) -> None:
    run(["cargo", "build", "--locked", "-p", "tswn_py"] + (["--release"] if release else []))

    if IMPORT_ROOT.exists():
        shutil.rmtree(IMPORT_ROOT)
    PKG_DIR.mkdir(parents=True, exist_ok=True)

    artifact = find_artifact(release)
    shutil.copy2(artifact, PKG_DIR / f"tswn_py{extension_suffix()}")
    for name in ["__init__.py", "_version.py", "__init__.pyi", "tswn_py.pyi", "py.typed"]:
        src = CRATE_DIR / "tswn_py" / name
        if src.exists():
            shutil.copy2(src, PKG_DIR / name)
    for src in (CRATE_DIR / "tswn_py").glob("_types_*.pyi"):
        shutil.copy2(src, PKG_DIR / src.name)

    sys.path.insert(0, str(IMPORT_ROOT))


def assert_close(actual: float, expected: float, label: str, eps: float = 1e-9) -> None:
    if abs(actual - expected) > eps:
        raise AssertionError(f"{label}: actual={actual!r}, expected={expected!r}")


def assert_equal(actual: Any, expected: Any, label: str) -> None:
    if actual != expected:
        raise AssertionError(f"{label}: actual={actual!r}, expected={expected!r}")


def stub_all(tree: ast.Module) -> set[str]:
    for node in tree.body:
        if not isinstance(node, ast.Assign):
            continue
        if any(isinstance(target, ast.Name) and target.id == "__all__" for target in node.targets):
            return set(ast.literal_eval(node.value))
    raise AssertionError("stub does not define __all__")


def verify_type_stubs(tswn_py: Any) -> None:
    extension_tree = ast.parse((CRATE_DIR / "tswn_py" / "tswn_py.pyi").read_text(encoding="utf-8"))
    init_tree = ast.parse((CRATE_DIR / "tswn_py" / "__init__.pyi").read_text(encoding="utf-8"))

    extension_names = {
        node.name for node in extension_tree.body if isinstance(node, (ast.ClassDef, ast.FunctionDef))
    }
    score_result = next(
        node for node in extension_tree.body if isinstance(node, ast.ClassDef) and node.name == "ScoreResult"
    )
    score_members = {node.name for node in score_result.body if isinstance(node, ast.FunctionDef)}
    init_imports = {
        alias.asname or alias.name
        for node in init_tree.body
        if isinstance(node, ast.ImportFrom) and node.module == "tswn_py"
        for alias in node.names
    }

    normalized_name = "default_custom_runtime_normalized_run"
    battle_replay_name = "battle_replay"
    assert_equal("errors" in score_members, True, "ScoreResult.errors stub")
    assert_equal(normalized_name in extension_names, True, "normalized-run extension stub")
    assert_equal(normalized_name in stub_all(extension_tree), True, "normalized-run extension __all__")
    assert_equal(normalized_name in init_imports, True, "normalized-run top-level re-export")
    assert_equal(normalized_name in stub_all(init_tree), True, "normalized-run top-level __all__")
    assert_equal(hasattr(tswn_py.ScoreResult, "errors"), True, "ScoreResult.errors runtime property")
    assert_equal(hasattr(tswn_py, normalized_name), True, "normalized-run runtime export")
    assert_equal(battle_replay_name in extension_names, True, "battle-replay extension stub")
    assert_equal(battle_replay_name in stub_all(extension_tree), True, "battle-replay extension __all__")
    assert_equal(battle_replay_name in init_imports, True, "battle-replay top-level re-export")
    assert_equal(battle_replay_name in stub_all(init_tree), True, "battle-replay top-level __all__")
    assert_equal(hasattr(tswn_py, battle_replay_name), True, "battle-replay runtime export")


@dataclass(frozen=True)
class PlayerStatus:
    id: int
    hp: int
    max_hp: int
    move_point: int
    attack: int
    defense: int
    speed: int
    agility: int
    magic: int
    mp: int
    resistance: int
    wisdom: int


def split_raw(raw: str) -> list[list[str]]:
    groups: list[list[str]] = []
    current: list[str] = []
    for line in raw.strip().splitlines():
        line = line.strip()
        if not line:
            if current:
                groups.append(current)
                current = []
        else:
            current.append(line)
    if current:
        groups.append(current)
    return groups


def collect_statuses(tswn_py: Any, raw: str) -> list[PlayerStatus]:
    runner = tswn_py.Runner.new_from_namerena_raw(raw)
    statuses: list[PlayerStatus] = []
    for player in runner.snapshot_players():
        statuses.append(
            PlayerStatus(
                id=player["id"],
                hp=player["hp"],
                max_hp=player["max_hp"],
                move_point=player["move_point"],
                attack=player["attack"],
                defense=player["defense"],
                speed=player["speed"],
                agility=player["agility"],
                magic=player["magic"],
                mp=player["magic_point"],
                resistance=player["resistance"],
                wisdom=player["wisdom"],
            )
        )
    return sorted(statuses, key=lambda item: item.id)


def build_diy_input(tswn_py: Any, raw: str, *, minions: bool) -> str:
    out_groups = []
    for group in split_raw(raw):
        out_groups.append("\n".join(tswn_py.to_diy(name, minions=minions) for name in group))
    return "\n\n".join(out_groups)


def verify_win_rate_apis(tswn_py: Any) -> None:
    raw = "mario\n\nluigi"
    old_rate = tswn_py.win_rate(raw, 8, thread=1)
    summary = tswn_py.win_rate_summary(raw, 8, thread=1)
    assert_close(summary.win_rate, old_rate, "win_rate_summary matches win_rate")
    assert_equal(summary.total, 8, "win_rate_summary total")
    assert_equal(summary.wins, round(old_rate * 8 / 100), "win_rate_summary wins")

    team = tswn_py.team_win_rate_summary("mario", "luigi", 8, thread=1)
    assert_equal(team.wins, summary.wins, "team_win_rate_summary wins")
    assert_equal(team.total, summary.total, "team_win_rate_summary total")
    assert_close(team.win_rate, summary.win_rate, "team_win_rate_summary rate")

    group_old = tswn_py.group_win_rate("mario", ["luigi", "peach"], 8, thread=1)
    group_summary = tswn_py.group_win_rate_summary("mario", ["luigi", "peach"], 8, thread=1)
    assert_equal([name for name, _ in group_summary], [name for name, _ in group_old], "group labels")
    for (old_name, old_rate), (new_name, result) in zip(group_old, group_summary, strict=True):
        assert_equal(new_name, old_name, "group result name")
        assert_close(result.win_rate, old_rate, f"group_win_rate_summary {old_name}")


def verify_score_and_namer_pf(tswn_py: Any) -> None:
    raw = "mario+luigi\npeach"
    pp_only = tswn_py.namer_pf(raw, 6, modes=["pp"], thread=1)
    assert_equal(len(pp_only), 2, "namer_pf row count")
    assert_equal(pp_only[0].modes, ["pp"], "namer_pf mode labels")
    assert_equal(pp_only[0].group, ["mario", "luigi"], "namer_pf plus parsing")
    assert_close(pp_only[0].scores[0], pp_only[0].total_score, "single namer_pf total")

    score = tswn_py.score("mario", 6, mode="normal", thread=1)
    one_group = tswn_py.namer_pf("mario", 6, modes=["pp"], thread=1)[0]
    assert_close(one_group.scores[0], score.score, "namer_pf pp matches score")
    assert_equal(score.total, 6, "score total")

    all_modes = tswn_py.namer_pf("mario", 4, thread=1)[0]
    assert_equal(all_modes.modes, ["pp", "pd", "qp", "qd"], "namer_pf default modes")
    assert_close(sum(all_modes.scores), all_modes.total_score, "namer_pf total")
    assert_equal(all_modes.as_line(0).count("|"), 4, "namer_pf line has sum column")


def verify_batch_and_pair(tswn_py: Any) -> None:
    targets = ["luigi", "peach"]
    players = ["mario", "luigi"]
    labels = ["mario-label", "dupe-label"]
    results = tswn_py.batch_rate(targets, players, 6, player_labels=labels, thread=1)
    assert_equal([r.label for r in results], labels, "batch_rate labels")

    mario_vs = [
        tswn_py.team_win_rate_summary("mario", target, 6, thread=1).win_rate
        for target in targets
    ]
    assert_close(results[0].avg_win_rate, sum(mario_vs) / len(mario_vs), "batch avg")
    assert_equal(results[0].valid_matchups, 2, "batch valid count")
    assert_equal(results[0].skipped_matchups, 0, "batch skipped count")

    assert_equal(results[1].valid_matchups, 1, "batch duplicate skip valid count")
    assert_equal(results[1].skipped_matchups, 1, "batch duplicate skip count")

    pair = tswn_py.pair_rate(["peach"], ["mario"], ["luigi", "mario"], head=1, n=4, thread=1)[0]
    assert_equal(pair.label, "mario", "pair label")
    assert_equal(pair.head, 1, "pair head")
    assert_equal(pair.selected, 1, "pair selected")
    assert_equal(len(pair.top_pairs), 1, "pair top pairs")
    assert_equal(pair.valid_matchups + pair.skipped_matchups, 2, "pair matchup accounting")
    assert_close(pair.final_score, pair.top_pairs[0][1], "pair final score for head=1")


def verify_to_diy_roundtrip(tswn_py: Any) -> None:
    raw = (
        "mario@red+fire\n"
        "luigi@red+heal\n\n"
        "peach@blue+shadow\n"
        "bowser@blue+poison"
    )
    diy_raw = build_diy_input(tswn_py, raw, minions=True)
    orig = collect_statuses(tswn_py, raw)
    diy = collect_statuses(tswn_py, diy_raw)
    assert_equal(diy, orig, "to_diy minions roundtrip statuses")

    old = tswn_py.to_diy("mario@red+fire", old=True)
    assert_equal("+diy[" in old, True, "to_diy old format")
    new = tswn_py.to_diy("mario@red+fire")
    assert_equal("+ol:" in new, True, "to_diy default ol format")
    with_minions = tswn_py.to_diy("mario@red+shadow", minions=True)
    assert_equal("+ol:" in with_minions, True, "to_diy minions ol format")

    try:
        tswn_py.to_diy("mario", old=True, minions=True)
    except ValueError:
        pass
    else:
        raise AssertionError("to_diy(old=True, minions=True) should raise ValueError")

    batch = tswn_py.to_diy_batch(["mario", "luigi"], old=True)
    assert_equal(len(batch), 2, "to_diy_batch length")
    assert_equal(all("+diy[" in item for item in batch), True, "to_diy_batch old entries")


def verify_icon_and_parsers(tswn_py: Any) -> None:
    info = tswn_py.icon_info("player@mario")
    same = tswn_py.icon_info("mario")
    assert_equal(info.border_style, same.border_style, "icon uses team name")
    assert_equal(info.shapes, same.shapes, "icon shapes")
    assert_equal(info.bg_color, same.bg_color, "icon bg")
    assert_equal(info.fg_colors, same.fg_colors, "icon fg")

    rgba = tswn_py.name_to_icon_rgba("mario")
    assert_equal(len(rgba), 16 * 16 * 4, "icon rgba length")
    png = tswn_py.name_to_png_bytes("mario")
    assert_equal(bytes(png[:8]), b"\x89PNG\r\n\x1a\n", "png signature")

    parsed = tswn_py.parse_group_lines("mario+luigi\n\npeach", False)
    assert_equal(parsed, ["mario\nluigi", "peach"], "parse_group_lines plus")
    parsed_double = tswn_py.parse_group_lines("mario+diy[1,2,3]++luigi", True)
    assert_equal(parsed_double, ["mario+diy[1,2,3]\nluigi"], "parse_group_lines double plus")


def verify_battle_replay(tswn_py: Any) -> None:
    replay = tswn_py.battle_replay("left@red\n\nright@blue\n", max_rounds=20_000)
    assert_equal(replay["finished"], True, "battle_replay finished")
    assert_equal(replay["truncated"], False, "battle_replay truncated")
    assert_equal(len(replay["initial_states"]), 2, "battle_replay initial states")
    assert_equal(len(replay["frames"]) > 0, True, "battle_replay frames")
    assert_equal(len(replay["winner_ids"]) > 0, True, "battle_replay winners")
    assert_equal(any(frame["rows"] for frame in replay["frames"]), True, "battle_replay rows")


def verify_signed_event_scores(tswn_py: Any) -> None:
    # 同一吸血用例覆盖规范回放、低层更新与归一化原始总分；不要按结算页规则过滤负分。
    raw = (ROOT / "crates/tswn_test/cases/runtime_stress/absorb-overheal-reraise-5.txt").read_text(encoding="utf-8")
    replay = tswn_py.battle_replay(raw, max_rounds=20_000)
    updates = [u for frame in replay["frames"] for u in frame["updates"]]
    assert_equal([(u["score"], u["param"]) for u in updates if u["score"] < 0], [(-1, None)], "signed replay score")
    run = tswn_py.default_custom_runtime_normalized_run(raw, 20_000)
    assert_equal(run["total_score"], 9514, "signed run total")
    assert_equal(sum(r["total_score"] for r in run["rounds"]), 9514, "signed round totals")
    runner = tswn_py.Runner.new_from_namerena_raw(raw)
    for _ in range(20_000):
        for update in runner.main_round().updates:
            if update.score < 0:
                assert_equal((update.score, update.to_dict()["score"], update.param), (-1, -1, None), "signed RunUpdate")
                return
        if runner.have_winner():
            break
    raise AssertionError("missing negative absorb score in Runner")


def verify_battle_session(tswn_py: Any) -> None:
    dto_tree = ast.parse((CRATE_DIR / "tswn_py" / "_types_battle.pyi").read_text(encoding="utf-8"))
    dto_keys = {
        node.name: {field.target.id for field in node.body if isinstance(field, ast.AnnAssign)}
        for node in dto_tree.body if isinstance(node, ast.ClassDef)
    }
    optional_keys = {
        node.name: {
            field.target.id for field in node.body
            if isinstance(field, ast.AnnAssign)
            and isinstance(field.annotation, ast.Subscript)
            and isinstance(field.annotation.value, ast.Name)
            and field.annotation.value.id == "NotRequired"
        }
        for node in dto_tree.body if isinstance(node, ast.ClassDef)
    }
    def shape(value: dict[str, Any], name: str) -> None:
        # 可选字段（例如非受控回放省略的 paused_actor）不要求出现；必填字段与额外字段仍严格校验。
        assert_equal((dto_keys[name] - optional_keys[name]) - set(value), set(), f"{name} missing required TypedDict keys")
        assert_equal(set(value) - dto_keys[name], set(), f"{name} unexpected TypedDict keys")

    fixture_dir = ROOT / "crates" / "tswn_test" / "cases" / "runtime_stress"
    for fixture in ["1v1-0f92cb76cc37fdc5.txt", "2v2-554f4128af707167.txt",
                    "ffa_8-16d11de1ebe1df41.txt", "3v3v3-0ace5df17b84e26a.txt"]:
        raw = (fixture_dir / fixture).read_text(encoding="utf-8")
        for budget in [1, 20_000]:
            session = tswn_py.BattleSession(raw, max_rounds=budget)
            assert_equal(session.is_failed(), False, "new session has no failure")
            assert_equal(session.status(), "running", "initial status")
            assert_equal(session.stop_reason(), None, "initial reason")
            assert_equal(session.result(), None, "initial result")
            assert_equal(iter(session) is session, True, "iterator identity")
            initial = session.initial_states()
            replay = tswn_py.battle_replay(raw, max_rounds=budget)
            shape(replay, "BattleReplay")
            assert_equal(initial, replay["initial_states"], "session initial parity")
            frames = list(session)
            assert_equal(frames, replay["frames"], "session exact frame parity")
            result = session.result()
            shape(result, "BattleResult")
            for key, value in result.items():
                assert_equal(value, replay[key], f"session result parity: {key}")
            assert_equal(session.current_states(), result["final_states"], "current final parity")
            assert_equal(session.frames_emitted(), len(frames), "frame count")
            assert_equal(session.rounds_advanced(), result["rounds_advanced"], "round count")
            assert_equal(session.is_done(), True, "terminal")
            assert_equal(session.is_failed(), False, "normal terminal has no failure")
            assert_equal(session.is_finished(), result["finished"], "finished")
            assert_equal(session.is_truncated(), result["truncated"], "truncated")
            assert_equal(session.status(), result["status"], "status")
            assert_equal(session.stop_reason(), result["stop_reason"], "reason")
            for _ in range(3):
                assert_equal(session.next_frame(), None, "terminal idempotence")
                assert_equal(list(session), [], "terminal iterator")
            for frame in frames:
                shape(frame, "BattleReplayFrame")
                for state in frame["states"]:
                    shape(state, "BattlePlayerState")
                for update in frame["updates"]:
                    shape(update, "BattleUpdate")
                for row in frame["rows"]:
                    shape(row, "BattleReplayRow")
                    for clip in row["clips"]:
                        shape(clip, "BattleReplayClip")
                        for part in clip["parts"]:
                            shape(part, "BattleReplayTextPart")
            # 返回的 Python 对象不能修改 Rust 会话快照。
            initial[0]["hp"] = -999
            assert_equal(session.initial_states(), replay["initial_states"], "snapshot ownership")
    for raw, kwargs, error_type, code in [
        ("", {}, tswn_py.InvalidInputError, "INVALID_INPUT"),
        ("a\n\nb", {"max_rounds": 0}, tswn_py.InvalidArgumentError, "INVALID_ARGUMENT"),
        ("a\n\nb", {"eval_rq": float("nan")}, tswn_py.InvalidArgumentError, "INVALID_ARGUMENT"),
    ]:
        try:
            tswn_py.BattleSession(raw, **kwargs)
        except error_type as error:
            assert_equal(error.code, code, "canonical Python error code")
        else:
            raise AssertionError("BattleSession accepted invalid input/options")

    extension = ast.parse((CRATE_DIR / "tswn_py" / "tswn_py.pyi").read_text(encoding="utf-8"))
    replay_stub = next(node for node in extension.body if isinstance(node, ast.FunctionDef) and node.name == "battle_replay")
    assert_equal(ast.unparse(replay_stub.returns), "BattleReplay", "precise replay return type")
    session_stub = next(node for node in extension.body if isinstance(node, ast.ClassDef) and node.name == "BattleSession")
    for method in session_stub.body:
        if isinstance(method, ast.FunctionDef):
            assert_equal(hasattr(tswn_py.BattleSession, method.name), True, f"session method {method.name}")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="验证 tswn_py 与 CLI 对齐的 helper、会话及回放契约")
    parser.add_argument("--release", action="store_true", help="构建并导入 release 产物（默认 debug）")
    parser.add_argument("--skip-build", action="store_true", help="复用现有独立导入目录，不构建；源码或依赖变化后先重新生成")
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    if not args.skip_build:
        prepare_import_tree(args.release)
    else:
        sys.path.insert(0, str(IMPORT_ROOT))

    tswn_py = importlib.import_module("tswn_py")
    print(f"imported tswn_py wrapper={tswn_py.wrapper_version_str()} core={tswn_py.core_version_str()}")

    checks = [
        verify_type_stubs,
        verify_win_rate_apis,
        verify_score_and_namer_pf,
        verify_batch_and_pair,
        verify_to_diy_roundtrip,
        verify_icon_and_parsers,
        verify_battle_replay,
        verify_signed_event_scores,
        verify_battle_session,
    ]
    for check in checks:
        print(f"[check] {check.__name__}", flush=True)
        check(tswn_py)

    print("OK: all Python CLI API verification checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
