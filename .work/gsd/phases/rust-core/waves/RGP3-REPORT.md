# RGP3 报告：`gate-runner.py` 的 `exec --log` 与 `state` CPU 读数

- 基线：`e44e040f351c8efe9135e3f8bc1ccba59aafdb3d`（派发时 `git log -1` 与任务书一致）
- 代码提交：`7d50fc2482ad335f36ba00cc22e6a188e5626230`（`feat(scripts): gate-runner exec --log, fix the CPU limit readout`，`refs #42`）。评审在收口前版本 `051fcfb9` 上进行（`PASS / 0 error + 2 minor`），两条 minor 收口后 amend 为现 hash（见 §3 第 6 条）；测试读数不变。
- 时间：开始 `2026-12-12 11:49`，代码提交 `11:52`，评审核对与收口 amend `12:00`；报告与评审日志为第二个提交
- 塔台收割注（2026-12-12）：本报告与评审日志原先被提交在**仓库根**的 `waves/` 下——任务书把路径写成了缩写 `waves/…`，lane 照字面执行——收割时挪进 `.work/gsd/phases/rust-core/waves/`，并去掉了开头一行本机路径；正文其余未改。

## ① 偏差

1. **门目录在测试里的落点**：任务书 §2.3 写「`TemporaryDirectory()` 作门目录」。照此写，`GATE_DIR` 在 `setUp` 里就已存在，第 3 用例「门目录没有被建出来」无法按字面断言。改为把 `TemporaryDirectory()` 的路径当父目录、`GATE_DIR = <父目录>/gate`（不预先创建）——第 2、5 用例由 runner 自己 `makedirs` 建出，第 3、4 用例断言它不存在。断言语义与任务书一致，且多覆盖了「跑完目录为空」以外的「目录根本没出现」。
2. 其余按任务书参考实现落地，未改设计。

## ② 改动

只动两个文件：`Scripts/gate-runner.py`（+51/−17）与新建 `Scripts/tests/test_gate_runner.py`（207 行）；两文件合计 +258/−17。

### `state` 的 CPU 上限键

`cmd_state()` 里：

```python
-        "nano_cpus": host.get("NanoCPUs"),
+        "nano_cpus": host.get("NanoCpus"),
```

Docker 接口 `HostConfig` 的键是 `NanoCpus`；旧拼写让实跑输出恒为 `"nano_cpus": null`。

### `exec --log`

`cmd_exec()`（列表 `--tail` 旁新增解析分支；`--log` 是开关，不消费下一个词）：

```python
     tail, rest, keep = 2000, [], False
     while args:
         if args[0] == "--tail" and len(args) > 1:
             tail, args = int(args[1]), args[2:]
+        elif args[0] == "--log":
+            keep, args = True, args[1:]
         else:
             rest.append(args.pop(0))
     if len(rest) != 1:
         sys.exit("usage: gate-runner.py exec [--log] [--tail N] '<shell command>'")
+    if not keep:
         ...  # 原内存路径原样移入此分支
    # Streamed to the file as it arrives: a long log never sits in memory.
    # The exec is created first, so an HTTP failure leaves no empty log.
    exec_id = _remote_exec(["sh", "-lc", rest[0]])
    with open(_new_log_path(), "xb") as out, open(os.devnull, "wb") as err:
        log_path = out.name
        code = _start_and_wait(exec_id, out, err, 3600)
    with open(log_path, "rb") as saved:
+        saved.seek(0, os.SEEK_END)
+        size = saved.tell()
+        saved.seek(max(0, size - tail))
+        sys.stdout.write(saved.read().decode("utf-8", "replace"))
+    print(f"\n[gate-runner] exec exit={code} log={log_path} bytes={size}")
```

文件名由工具起，命令行字符不进入 `open()`；`"xb"` 独占创建，同名文件或预置符号链接直接失败而不跟随：

```python
def _new_log_path():
    os.makedirs(GATE_DIR, exist_ok=True)
    return os.path.join(GATE_DIR, f"exec-{time.time_ns()}.log")
```

`import time` 加入；模块文档字符串与 `exec` 用法串同步为 `exec [--log] [--tail N] …`，说明只有给了 `--log` 才写一个本机文件、文件名由工具起、独占创建、页脚给出路径与字节数。

### 测试

`Scripts/tests/test_gate_runner.py`：`importlib` 按路径加载带横杠的文件名；`ThreadingHTTPServer` 在 `127.0.0.1` 起假 Docker 接口（创建 exec、多路复用流三帧、exec inspect、容器 inspect），记录每个请求的方法/路径/`X-API-Key`/体；`setUp` 替换 `GATE_DIR`、`_origin`、`_OPENER`（空 `ProxyHandler`）并注入环境变量，`tearDown` 关服务器、清临时目录、恢复三个全局量。五个用例：

1. `state` 的 `nano_cpus == 3000000000`；
2. `exec --log --tail 6 "echo hi"`：退出码 1；恰好一个 `exec-*.log`，内容恰为 35 字节 stdout（stderr 帧不在内）；回显以最后 6 字节 `456789` + 换行 + 页脚开头，页脚含 `exit=3`、`log=<该文件>`、`bytes=35`；请求头 `X-API-Key: test-key`；创建 exec 的 `Cmd == ["sh","-lc","echo hi"]`；
3. `exec --tail 100 "echo hi"`（无 `--log`）：门目录不存在，回显 == 35 字节 + `\n[gate-runner] exec exit=3 bytes=35\n`；
4. `exec --log ../escape "echo hi"`：`--log` 不吃参数 → 两个词 → usage 退出；没有文件；假服务器零请求；
5. 两次 `exec --log "echo hi"`：各退出 1；恰两个 `*.log`、名字不同、内容均为 35 字节。

## ③ 验证

按任务书次序实跑（全部在最后一次编辑之后）。

1. **先写测试、先跑红**（未改 runner）：

```
Ran 5 tests in 2.573s

FAILED (failures=1, errors=2)
```

通过 2 条（第 3、4 用例 = 护栏），红 3 条：`test_state_reads_nano_cpus`（`None != 3000000000`）、`test_exec_log_streams_to_a_file_and_echoes_its_tail` 与 `test_two_logged_runs_keep_separate_files`（此时 `--log` 不被识别，门目录不存在，列目录 `FileNotFoundError`）。与任务书预期 2/3 一致。

2. **改后同一条命令**（最后一次编辑之后）：

```
Ran 5 tests in 2.551s

OK
```

5 / 5 通过。

3. 用法输出：

```
$ uv run python3 Scripts/gate-runner.py
Run a gate in the `lightamer-ci` container on QNAP through Portainer's Docker
API proxy.
...
URL). Redirects are refused. `exec` writes no local file unless given
`--log`: then it streams the output into one file in the gate directory, named
by the tool and created exclusively, and echoes that file's tail. `put` takes
a bare name, never a path, and finds the tar as `<name>.tar` inside one fixed
directory (`lightamer-gate` under the local temp directory). The remote
directory must be a normalised absolute path under `/tmp` or
`/mnt/lightamer` (the named volume).
...
Usage (Python 3, standard library only):
  python3 gate-runner.py state
  python3 gate-runner.py exec [--log] [--tail N] '<shell command>'
  python3 gate-runner.py put <tar-name> <dir-in-container>
  python3 gate-runner.py start '<shell command>'
...

$ uv run python3 Scripts/gate-runner.py exec
usage: gate-runner.py exec [--log] [--tail N] '<shell command>'
（退出码 1）
```

4. `git diff` 通读：`if not keep:` 分支与基线函数体逐字一致（只多一层缩进与前置的 `exec_id = …` 行随移）；差异只在解析、日志分支、`_new_log_path`、文档字符串、`import time`、`nano_cpus` 键。无真实主机名/凭据（占位只用 `fake.ts.net`）。

5. 反向对照（评审实例在 `/tmp` 临时副本上做；读数正本见 `RGP3-review.log`（与本报告同目录））：
   - (a) 副本把 `NanoCpus` 改回 `NanoCPUs`：`Ran 5` / `FAILED (failures=1)`，仅 `test_state_reads_nano_cpus` 红（`None != 3000000000`），其余 4 绿；
   - (b) 副本删掉 `--log` 解析分支：`Ran 5` / `FAILED (errors=2)`，红 = `test_exec_log_streams_to_a_file_and_echoes_its_tail`、`test_two_logged_runs_keep_separate_files`（均 `FileNotFoundError` 于列门目录），其余 3 绿；`test_log_takes_no_argument` 缺解析时仍绿属预期（三个位置参数 → usage、零请求）。

6. 评审结论 `PASS / 0 error + 2 minor`（`RGP3-review.log`（与本报告同目录） 第一行）。两条 minor 均已收口：
   - ① `--log` 分支的 stderr 从「`BytesIO` 全量驻留」改为 `open(os.devnull, "wb")` 流式丢弃（语义不变，仍是丢弃），注释「a long log never sits in memory」由此对 stdout 与 stderr 都成立；
   - ② 先创建 exec 实例、再以 `"xb"` 打开日志文件，`_remote_exec` 的 HTTP 失败不再留下空 `exec-*.log`。

   收口后重跑：`Ran 5 tests in 2.586s` / `OK`；`git diff --name-only e44e040f..HEAD` 仍恰两文件；`if not keep:` 分支未动。

## ④ 真实环境

真实 Portainer 实跑：**未验**，由塔台代跑。本 lane 没有也不去取凭据，未对真实 Portainer / Infisical 发任何请求；所有网络交互只在 `127.0.0.1` 的假服务器上。

## ⑤ 遗留

1. **测试没有接进任何门**：要手动跑 `uv run python3 -B -m unittest Scripts/tests/test_gate_runner.py`。仓库里的 Python 脚本此前没有测试，这是第一个，是否纳入门由塔台裁。
2. **`exec-*.log` 无清理 / 轮转**：工具为手工调用，页脚给出路径，文档未承诺清理；同纳秒文件名撞车会以未捕获 `FileExistsError` 失败（概率可忽略，`"xb"` 的严格性正是所需语义）。
3. **`NanoCpus` 真值未对真机核对**：本 lane 与评审都只按 Docker API 文档判断（纪律禁止连真机）；若上游 Docker / Podman 版本对键名有变体，`nano_cpus` 仍会读出 null——本补丁只修一处拼写，无双键兜底。
4. `AGENTS.md`「Where the gate runs」一节「它不写本地文件」一句需塔台在收割时同步（本 lane 按红线未动）。
