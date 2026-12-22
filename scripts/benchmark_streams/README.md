# 复现 Natural Earth 流式写入基准

在仓库根目录运行。需要 Linux、Python 3.11 以上、Rust、curl、PostgreSQL 客户端和本地 PostGIS。为实验新建空数据库，将 `PGHOST` 指向本地 Unix socket 目录，并设置 `PGPORT`、`PGUSER`、`PGDATABASE`。数据库应已启用 PostGIS。脚本在其中创建 `features` 和 `segments` 两张 unlogged 表。每次准备数据使用新目录和新库。

```bash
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

将 CPU 编号改为本机允许的不同逻辑 CPU。准备脚本从 Natural Earth 下载数据。若上游文件更新，校验和会变化，此时需要使用清单所列版本。主测试各运行三轮。按输入、模式和样本分组，取 `seconds` 和 `rss_kib` 的中位数。按 `rows / median(seconds)` 计算写入吞吐量。若系统不允许读取子进程临时文件信息，`spool_bytes` 可能显示 0。

主测试只统计写入进程。报告另附本次运行中单独观测的 PostgreSQL 后端进程数据。补充测试分别测量铁路前缀和显式指定专题图层的 NDJSON。见[测试报告](../../docs/benchmarks/STREAMS.md)。

## 外部排序前后对照

在同一数据目录中，使用已准备好的 `features` 和 `segments` 表。将两个 Release CLI 的路径分别放入 `BEFORE` 和 `AFTER`。需要约 10 GiB 可用空间。千万行数据从原始几何的前 500 万条边派生，每条边及其起点各写一行。下列步骤只在准备阶段创建 `edge_vertex` 表。

```bash
psql -X -v ON_ERROR_STOP=1 -f "$src/prepare-ten.sql"
cp "$src/ten.sql" .
psql -XAt -v ON_ERROR_STOP=1 -c "SELECT json_build_object('id',id,'ewkb',encode(wkb,'hex'),'properties',properties) FROM ($(cat ten.sql)) r" >ten.ndjson
python3 "$src/external.py" "$BEFORE" "$AFTER" --cores 2 3 >external.jsonl
"$AFTER" decode after.ten.ndjson.spatial.topobuf decoded.ndjson --to ewkb-ndjson --force
python3 "$src/check_ten.py" decoded.ndjson
```

对照脚本逐文件执行 `cmp`。千万行校验使用独立的内存映射读取输入，校验器占用不计入写入进程。详见[外部排序实测](../../docs/benchmarks/EXTERNAL.md)。
