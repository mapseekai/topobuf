use std::{fs, process::Command};
use topobuf::{Limits, Reader};

#[test]
fn ndjson_defaults_to_joint_chunks_and_keeps_legacy_flag() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("lines.ndjson");
    let output = dir.path().join("lines.topobuf");
    let mut data = String::new();
    for x in [4, 0] {
        for layer in ["a", "b"] {
            data.push_str(
                &serde_json::json!({
                    "type":"Feature","topobuf:layer":layer,"id":x,"properties":{},
                    "geometry":{"type":"LineString","coordinates":[[x,0],[x+1,1]]}
                })
                .to_string(),
            );
            data.push('\n');
        }
    }
    fs::write(&input, data).unwrap();
    let run = |flags: &[&str]| {
        let r = Command::new(env!("CARGO_BIN_EXE_topobuf"))
            .arg("encode")
            .arg(&input)
            .arg(&output)
            .args([
                "--force",
                "--from",
                "geojson-ndjson",
                "--chunk-features",
                "2",
            ])
            .args(flags)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        fs::read(&output).unwrap()
    };
    let joint = run(&[]);
    assert_eq!(joint, run(&["--partition", "spatial"]));
    let layer = run(&["--partition", "layer"]);
    assert_eq!(layer, run(&["--spatial-sort"]));
    assert_ne!(layer, run(&["--partition", "sequential"]));
    for (bytes, count) in [(joint, 2), (layer, 1)] {
        let mut r = Reader::open(std::io::Cursor::new(bytes), Limits::default()).unwrap();
        assert_eq!(r.index().entries.len(), 2);
        for i in 0..2 {
            assert_eq!(r.read_chunk_proto(i).unwrap().layers.len(), count);
        }
    }
}
