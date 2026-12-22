# TopoBuf CLI 0.3.0-alpha.1

## Read the sample

Extract the archive into a new directory. Run the commands in that directory. On Windows, use `./topobuf.exe`. The Linux binary requires glibc and OpenSSL 3.

```sh
./topobuf --version
./topobuf inspect adjacent.topobuf --verify
./topobuf decode adjacent.topobuf restored.geojson
./topobuf encode adjacent.geojson local.topobuf --partition spatial --compression auto-zstd
./topobuf validate local.topobuf
```

The sample has two adjacent polygons. Validation reports two features in one chunk. The CLI refuses to overwrite output files unless you add `--force`.

The default `--partition spatial` groups nearby features across layers. Use `--partition layer` for independent spatial ordering or `--partition sequential` to preserve input order within each layer. Sorting changes row numbers. To share files with a 0.2.2 reader, keep the default compression. A 0.2.2 reader rejects frames with codec 4.

## 读取示例

将压缩包解压到新目录，在该目录运行上面的命令。Windows 用户使用 `./topobuf.exe`。Linux 版本依赖 glibc 和 OpenSSL 3。

`inspect --verify` 会校验所有块。示例包含两个相邻多边形，校验结果应为一个块、两个要素。默认情况下，命令会保留已有文件。只有确定要覆盖时才加 `--force`。

默认的 `--partition spatial` 将不同图层的相邻要素放在一起。使用 `--partition layer` 逐层空间排序，使用 `--partition sequential` 保留各图层的输入顺序。空间排序会改变行号。若接收方使用 0.2.2 读取器，请保留默认压缩方式。该版本无法读取编号为 4 的压缩帧。

## License

Apache-2.0. See `LICENSE`.
