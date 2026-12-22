# TopoBuf CLI 0.3.0-alpha.1

## 中文说明

将预览包解压到空目录，在目录内运行以下命令。Windows 请把 `./topobuf` 换为 `./topobuf.exe`。Linux 二进制依赖 glibc 与 OpenSSL 3。

```sh
./topobuf --version
./topobuf inspect adjacent.topobuf --verify
./topobuf decode adjacent.topobuf restored.geojson
./topobuf encode adjacent.geojson local.topobuf --partition spatial --compression auto-zstd
./topobuf validate local.topobuf
```

示例数据包含两个相邻多边形，`inspect --verify` 应输出一个块、两个要素。命令默认不覆盖已有输出文件，确认覆盖时显式添加 `--force`。

- `--partition spatial`（默认）跨图层按 XY Morton 键聚拢相邻要素。
- `--partition layer` 按图层分别空间排序（兼容 `--spatial-sort`）。
- `--partition sequential` 保留各层输入顺序。两种排序模式都会改变行号，请用显式 ID 追踪要素。
- `--compression auto-zstd` 逐块对比 Zstd 与字节重排 Zstd（codec `4`）并取较小者。若接收端使用 `0.2.2` 读取器，请保留默认 Zstd，因为旧读取器无法读取 codec `4` 帧。

## English instructions

Extract the archive into an empty directory and run the commands above from that directory. On Windows, invoke `./topobuf.exe`. The Linux binary requires glibc and OpenSSL 3.

The bundled sample holds two adjacent polygons, so `inspect --verify` reports one chunk and two features. Existing output files stay untouched unless you pass `--force`.

- `--partition spatial` (default) groups nearby features across all layers by XY Morton key.
- `--partition layer` sorts each layer independently (alias `--spatial-sort`).
- `--partition sequential` preserves input order inside each layer. Both spatial modes change row numbers, so use explicit feature IDs when order matters.
- `--compression auto-zstd` picks the smaller of Zstd and byte-shuffled Zstd (codec `4`) for each chunk. Keep the default Zstd codec if a `0.2.2` reader must open the file, since `0.2.2` rejects codec `4` frames.

## License

Apache-2.0. See `LICENSE`.
