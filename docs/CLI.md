# TopoBuf CLI 0.3.0-alpha.1

## Read the sample

Extract the archive into a fresh directory and run the commands below inside it. On Windows, invoke `./topobuf.exe`. The Linux binary requires glibc and OpenSSL 3.

```sh
./topobuf --version
./topobuf inspect adjacent.topobuf --verify
./topobuf decode adjacent.topobuf restored.geojson
./topobuf encode adjacent.geojson local.topobuf --partition spatial --compression auto-zstd
./topobuf validate local.topobuf
```

The sample contains two adjacent polygons, so validation reports two features in one chunk. Existing output files stay untouched unless you pass `--force`.

The default `--partition spatial` groups nearby features across layers. Pass `--partition layer` for independent per-layer spatial ordering, or `--partition sequential` to keep input order within each layer. Either sorting mode changes row numbers. Stick with the default Zstd compression if a 0.2.2 reader must open the file, since 0.2.2 rejects codec 4 frames.

## 读取示例

将压缩包解压到新目录，并在该目录执行上面的命令。Windows 上使用 `./topobuf.exe`，Linux 二进制依赖 glibc 和 OpenSSL 3。

`inspect --verify` 会校验全部块。示例包含两个相邻多边形，校验结果应为一个块、两个要素。命令默认不覆盖已有文件，确认要覆盖时再加 `--force`。

默认的 `--partition spatial` 会把不同图层的相邻要素聚到一起。`--partition layer` 按图层分别做空间排序，`--partition sequential` 则保留各层输入顺序，但空间排序会改变行号。如果接收端仍在使用 0.2.2 读取器，请保留默认 Zstd 压缩，因为 0.2.2 无法读取编号为 4 的压缩帧。

## License

Apache-2.0. See `LICENSE`.
