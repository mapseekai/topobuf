# 复现 Natural Earth 流式写入基准

在仓库根目录执行。需要 Linux、Python 3.11 或更高版本、Rust、`curl`、PostgreSQL 客户端和本地 PostGIS。先建一个启用了 PostGIS 的空数据库，把 `PGHOST` 指向本地 Unix socket 目录，并设置 `PGPORT`、`PGUSER` 和 `PGDATABASE`。脚本会在库里建 `features` 和 `segments` 两张 unlogged 表，每次跑请用新目录和新库。

```sh
set -euo pipefail
cargo build --locked --release --workspace
cargo build --locked --release -p topobuf --example arc_stats
export PATH="$PWD/target/release:$PWD/target/release/examples:$PATH"
export TOPOBUF_DATABASE_URL="host=$PGHOST port=$PGPORT user=$PGUSER dbname=$PGDATABASE sslmode=disable"
src="$PWD/scripts/benchmark_streams"
mkdir -p out
cd "$(mktemp -d out/streams.XXXXXX)"
bash "$src/prepare.sh"
python3 "$src/run.py" postgis 2 >pg.jsonl & pg=$!
python3 "$src/run.py" ndjson 3 >nd.jsonl & nd=$!
wait "$pg"
wait "$nd"
python3 "$src/check.py" >checks.jsonl
python3 "$src/run.py" postgis 2 --prefixes >pg-prefix.jsonl & pg=$!
python3 "$src/run.py" ndjson 3 --prefixes >nd-prefix.jsonl & nd=$!
wait "$pg"
wait "$nd"
python3 "$src/topics.py" 1 >topics.jsonl
```

请把命令里的 CPU 编号换成当前机器允许的不同逻辑 CPU。准备脚本会从 Natural Earth 下载数据，如果上游文件有更新导致校验和不一致，需要使用清单列出的版本。主测试各跑三轮，按输入、模式和样本分组后取 `seconds` 和 `rss_kib` 的中位数，吞吐量按 `rows / median(seconds)` 计算。如果系统不让读子进程临时文件信息，`spool_bytes` 会显示为 0。

主测试只统计写入进程，报告里另附了单独采样的 PostgreSQL 后端数据。补充测试分别测铁路前缀和显式专题图层的 NDJSON，结果见 [测试报告](../../docs/benchmarks/STREAMS.md)。

## 外部排序前后对照

在同一个数据目录里复用 `features` 和 `segments` 表，把两个 Release CLI 的路径分别放进 `BEFORE` 和 `AFTER`，并预留约 10 GiB 可用磁盘。千万行数据从原始几何的前 500 万条边派生（每条边和它的起点各写一行），准备阶段会建一张 `edge_vertex` 表。

```sh
psql -X -v ON_ERROR_STOP=1 -f "$src/prepare-ten.sql"
cp "$src/ten.sql" .
psql -XAt -v ON_ERROR_STOP=1 -c "SELECT json_build_object('id',id,'ewkb',encode(wkb,'hex'),'properties',properties) FROM ($(cat ten.sql)) r" >ten.ndjson
python3 "$src/external.py" "$BEFORE" "$AFTER" --cores 2 3 >external.jsonl
"$AFTER" decode after.ten.ndjson.spatial.topobuf decoded.ndjson --to ewkb-ndjson --force
python3 "$src/check_ten.py" decoded.ndjson
```

对照脚本会逐文件跑 `cmp`。千万行校验通过独立的内存映射读取输入，占用内存不计入写入进程。详见 [外部排序实测](../../docs/benchmarks/EXTERNAL.md)。
