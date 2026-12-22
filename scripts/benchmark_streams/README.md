# Natural Earth 流式写入基准复现

在仓库根目录执行。需要 Linux、Python `3.11+`、Rust、`curl`、PostgreSQL 客户端与本地 PostGIS。先建一个空 PostGIS 库，设置 `PGHOST`（Unix socket 目录）、`PGPORT`、`PGUSER` 与 `PGDATABASE`。

## 1. 基线测试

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

CPU 编号可按本机配置替换。若上游 Natural Earth 文件校验和变化，请使用清单列出的版本。结果说明见 [基线报告](../../docs/benchmarks/STREAMS.md)。

## 2. 外部排序前后对照

在同一数据目录复用 `features` 和 `segments` 表，把两个 Release CLI 路径放入 `BEFORE` 和 `AFTER`，预留约 10 GiB 可用磁盘。

```sh
psql -X -v ON_ERROR_STOP=1 -f "$src/prepare-ten.sql"
cp "$src/ten.sql" .
psql -XAt -v ON_ERROR_STOP=1 -c "SELECT json_build_object('id',id,'ewkb',encode(wkb,'hex'),'properties',properties) FROM ($(cat ten.sql)) r" >ten.ndjson
python3 "$src/external.py" "$BEFORE" "$AFTER" --cores 2 3 >external.jsonl
"$AFTER" decode after.ten.ndjson.spatial.topobuf decoded.ndjson --to ewkb-ndjson --force
python3 "$src/check_ten.py" decoded.ndjson
```

结果说明见 [外部排序实测](../../docs/benchmarks/EXTERNAL.md)。
